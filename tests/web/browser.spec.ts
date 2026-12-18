import { expect, type Page } from "@playwright/test";
import { once } from "node:events";
import { createServer } from "node:http";
import { connect } from "node:net";
import { framedSession } from "../connect/session.mjs";
import { activeThread, openSeededThread } from "./checkout";
import { call, startPeer } from "./daemon";
import { newChatOn } from "./pairing";
import { hostThatLeaves } from "./outage";
import { clickAndWaitForHistory, scenarioTest as test } from "./scenarios";

const server = createServer((req, res) => {
  res.setHeader("Content-Type", "text/html; charset=utf-8");
  res.setHeader("Content-Security-Policy", "frame-ancestors 'none'");
  if (req.url === "/anchors") {
    res.end(`<!doctype html><title>Browser fixture</title><style>
      body{height:2100px;padding-top:260px;margin:0}
      button{display:block;width:220px;height:64px;padding:0}
      span{display:block;width:200px;line-height:42px}
    </style>
    <button id="save" onclick="document.body.style.background='aliceblue';document.title='Interacted'"><span class="text">Save</span></button>
    <script>addEventListener("scroll", () => document.title = "Scrolled " + scrollY)</script>`);
    return;
  }
  if (req.url === "/motion") {
    res.end(`<!doctype html><title>Browser fixture</title><script>
      let delta = 0, moved = false;
      const report = () => { document.title = (moved ? "Moved " : "Still ") + delta; };
      addEventListener("wheel", event => { delta += event.deltaY; report() });
      addEventListener("mousemove", () => { moved = true; report() });
    </script>`);
    return;
  }
  if (req.url === "/measure") {
    res.end(`<!doctype html><meta charset="utf-8"><title>Browser fixture</title>
      <style>body{margin:0}button{display:block;width:200px;height:70px}main{height:5000px;width:280px;background:repeating-linear-gradient(15deg,#123,#abc 17px,#fff 60px)}</style>
      <button onclick="document.body.style.background = document.body.style.background === 'blue' ? 'red' : 'blue'">Toggle</button>
      <button onclick="start()">Scroll</button><main></main>
      <script>
      function start() {
        document.body.style.background = "black";
        const move = () => {
          if (scrollY >= 3060) { document.body.style.background="lime"; return }
          scrollBy(0,30);
          requestAnimationFrame(move);
        };
        requestAnimationFrame(move)
      }
      </script>`);
    return;
  }
  res.end(`<!doctype html><meta charset="utf-8"><title>${req.url === "/next" ? "Next page" : "Browser fixture"}</title>
    <style>body{margin:0}button,input,a{display:block;margin:0;box-sizing:border-box;width:260px;height:68px;font:22px sans-serif}</style>
    <button onclick="this.textContent='Clicked';document.body.style.background='orange'">Click me</button>
    <input aria-label="Name" oninput="document.querySelector('button').textContent=this.value">
    <a href="/next">Next page</a>
    <button onclick="this.textContent=prompt('Display name', 'Guest') ?? 'Dismissed'">Prompt</button>
    <a href="/next" target="_blank">Popup</a>
    <select aria-label="Language" style="width:200px;height:58px" onchange="document.title=this.value">
      <option>English</option><optgroup disabled label="Locked"><option>Unavailable</option></optgroup>
      <option hidden>Internal</option><option>中文</option>
    </select>
    <script>
      console.log("preview ready");
      if (location.pathname.startsWith("/preview-")) {
        for (const link of document.links) {
          link.onpointermove = () => document.title = "Over " + link.textContent;
        }
      }
    </script>`);
});

let url: string;
test.beforeAll(async () => {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("No fixture address");
  url = `http://127.0.0.1:${address.port}/`;
});
test.afterAll(async () => {
  const closed = once(server, "close");
  server.close();
  server.closeAllConnections();
  await closed;
});

const browserTabs = (page: Page) => page.getByTestId(/^tab-browser-web_[A-Z0-9]+$/);

async function openPage(page: Page, path = "") {
  const id = (key: string) => page.getByTestId(key);
  await id("details-browser").click();
  const address = id("browser-address").locator("input");
  await expect(address).toBeVisible({ timeout: 12000 });
  await address.fill(url + path);
  await address.press("Enter");
  await expectPage(page);
}

async function expectPage(page: Page) {
  const id = (key: string) => page.getByTestId(key);
  await expect(id("browser-location")).toContainText(new URL(url).host, { timeout: 12000 });
  await expect(browserTabs(page)).toContainText("Browser fixture");
  await expect(id("browser-frame")).toBeVisible();
  await expect(id("browser-annotate")).toBeEnabled();
  await expect(id("browser-keyboard")).toBeAttached();
}

async function pickButton(page: Page, name: string) {
  await page.getByTestId("browser-annotate").click();
  await expect(page.getByTestId("browser-done")).toBeVisible();
  await page.getByTestId("browser-surface").click({ position: { x: 74, y: 36 } });
  await expect(page.getByTestId("browser-chip-1")).toHaveAttribute("aria-label", `button · ${name}`);
  await expect(page.getByTestId("browser-note-input").locator("textarea")).toBeFocused();
}

test("the browser accepts an address before the host opens a tab", async ({ page, startChat }) => {
  const open = Promise.withResolvers<() => void>();
  const attach = Promise.withResolvers<() => void>();
  const navigations: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "browser.open") return open.resolve(() => server.send(data));
      if (op === "browser.attach") return attach.resolve(() => server.send(data));
      if (op === "browser.act" && params.action.type === "navigate") navigations.push(params.action.address);
      server.send(data);
    });
  });
  await startChat("attach", "Open a slow browser");
  await page.getByTestId("details-browser").click();
  const start = await open.promise;
  const address = page.getByTestId("browser-address").locator("input");
  await expect(page.getByTestId("browser-toolbar")).toBeVisible();
  await expect(address).toBeEditable();
  await address.fill(url);
  start();
  const connect = await attach.promise;
  await expect(address).toBeFocused();
  await expect(address).toHaveValue(url);
  await address.press("Enter");
  await expect(address).toHaveValue(url);
  await expect(page.getByTestId("browser-message")).toHaveCount(0);
  connect();
  await expectPage(page);
  expect(navigations).toEqual([url]);
});

test("submitting an address before opening survives a tab switch without taking focus back", async ({ page, startChat }) => {
  const open = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      if (JSON.parse(String(data)).op === "browser.open") open.resolve(() => server.send(data));
      else server.send(data);
    });
  });
  await startChat("attach", "Open a page in the background");
  await page.getByTestId("details-browser").click();
  const start = await open.promise;
  const address = page.getByTestId("browser-address").locator("input");
  await address.fill(url);
  await address.press("Enter");
  await expect(address).toHaveValue(url);
  await page.getByTestId("workbench-add-trigger").click();
  await page.getByTestId("add-files").click();
  const files = page.getByTestId("tab-files");
  await expect(files).toHaveAttribute("aria-selected", "true");
  start();
  const browser = browserTabs(page);
  await expect(browser).toBeVisible();
  await expect(files).toHaveAttribute("aria-selected", "true");
  await browser.click();
  await expectPage(page);
});

test("browser settings persist a named profile, link handling, project overrides and recording defaults", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  const { project } = await activeThread(page, baseURL!);
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  const access = id("setting-browser-access");
  await expect(access).toBeChecked();
  await id("settings-browser-project").click();
  await id(`settings-browser-project-${project.project_id}`).click();
  await expect(id("browser-profile-add")).toBeHidden();
  await access.click();
  await expect(access).not.toBeChecked();
  await id("settings-row-browser.access-reset").click();
  await expect(access).toBeChecked();
  await id("settings-browser-project").click();
  await id("settings-browser-project-default").click();
  await id("browser-profile-add").click();
  await id("browser-editor-input").locator("input").fill("Staging");
  await id("browser-editor-save").click();
  const staging = id("settings-page-browser").getByText("Staging", { exact: true });
  await expect(staging).toBeVisible();
  await id("setting-browser-fps").click();
  await id("setting-browser-fps-fps60").click();
  await expect(id("setting-browser-fps")).toContainText("60 fps");
  await id("setting-browser-links").click();
  await clickAndWaitForHistory(id("setting-browser-links-system"));
  await expect(id("setting-browser-links")).toContainText("System browser");
  await page.reload();
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  await expect(staging).toBeVisible();
  await expect(id("setting-browser-fps")).toContainText("60 fps");
  await expect(id("setting-browser-links")).toContainText("System browser");
  await id("settings-row-browser.links-reset").click();
  await id("setting-browser-fps").click();
  await id("setting-browser-fps-fps30").click();
  await expect(id("setting-browser-fps")).toContainText("30 fps");
  await page.getByTestId(/^browser-profile-[0-9A-Z]{26}$/).click();
  await id("browser-profile-remove").click();
  await id("confirm-accept").click();
  await expect(staging).toHaveCount(0);
});

test("a real page receives input, survives hiding and sends a selection without consuming the composer draft", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Review the browser selection");
  await expect(id("conversation")).toContainText("No attachments or file mentions.");
  await openPage(page);
  const surface = id("browser-surface");
  await surface.click({ position: { x: 74, y: 36 } });
  await pickButton(page, "Clicked");
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await surface.click({ position: { x: 61, y: 98 } });
  await page.keyboard.insertText("中文输入");
  await id("close-workbench").click();
  await expect(id("browser-mini")).toBeVisible();
  await id("browser-mini-expand").click();
  await expect(id("browser-frame")).toBeVisible();
  await id("composer-input").locator("textarea").fill("Keep this draft");
  await pickButton(page, "中文输入");
  await id("browser-note-input").locator("textarea").fill("Move the button");
  await id("browser-note-submit").click();
  await expect(id("conversation")).toContainText("Move the button");
  const line = page.locator('[data-testid^="bubble-text-"]').filter({ hasText: "Move the button" });
  await expect(line).toHaveCSS("height", "24px");
  await expect(id("conversation")).toContainText("selection-1.png");
  await expect(id("composer-input")).toContainText("Keep this draft");
  await id("browser-viewport").click();
  await id("browser-viewport-phone").click();
  await expect(id("browser-status")).toContainText("390 × 844");
  await id("browser-fit").click();
  await expect(id("browser-status")).toBeHidden();
  await id("close-workbench").click();
});

test("a queued browser annotation keeps its reference and screenshot alongside queue actions", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("steer", "Queue a browser annotation");
  await expect(id("conversation")).toContainText("Send a follow-up prompt");
  await openPage(page);
  await pickButton(page, "Click me");
  await id("browser-note-input").locator("textarea").fill("Move the button");
  await id("browser-note-submit").click();
  const queued = id("queued-message").filter({ hasText: "Move the button", visible: true });
  await expect(queued.getByTestId("selection-context-chip")).toHaveText("1 · button");
  const screenshot = queued.getByRole("img", { name: "selection-1.png" });
  await expect(screenshot).toBeVisible();
  const box = (await screenshot.boundingBox())!;
  expect(box.width / box.height).toBeCloseTo(2, 1);
  await queued.hover();
  await expect(queued.getByTestId("queue-edit")).toBeEnabled();
  await queued.getByTestId("queue-remove").click();
  await expect(queued).toHaveCount(0);
  await id("stop").click();
  await expect(id("stop")).toBeHidden();
});

test("focused browser shortcuts, rapid edits and scaled area notes stay inside the page", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Check focus in the browser");
  await openPage(page);
  const surface = id("browser-surface");
  await surface.click({ position: { x: 54, y: 94 } });
  await page.keyboard.insertText("中文");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.type("hello");
  await page.keyboard.press("Backspace");
  await page.keyboard.insertText("验");
  await pickButton(page, "中hell验文");
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await surface.click({ position: { x: 54, y: 94 } });
  await expect(id("browser-keyboard").locator("input")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+l");
  const address = id("browser-address").locator("input");
  await expect(address).toBeFocused();
  await expect(address).toHaveValue(url);
  await address.press("Escape");
  await expect(id("browser-location")).toBeVisible();
  await id("browser-viewport").click();
  await id("browser-viewport-phone").click();
  await expect(id("browser-status")).toContainText("390 × 844");
  await expect(id("browser-keyboard")).toBeAttached();
  await id("browser-annotate").click();
  await expect(id("browser-done")).toBeVisible();
  const box = (await surface.boundingBox())!;
  const x = box.x + 14;
  const y = box.y + 16;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 145, y + 83, { steps: 5 });
  await page.mouse.up();
  await expect(id("browser-note")).toContainText("Area");
  await expect(id("browser-selected-1")).toHaveCSS("width", "145px");
  await id("browser-note-input").locator("textarea").fill("Adjust this area");
  await id("browser-note-submit").click();
  await expect(id("conversation")).toContainText("selection-1.png");
  await id("close-workbench").click();
});

test("a pending native input reset cannot resend text after a remote backspace or focus change", async ({ page, startChat }) => {
  await startChat("attach", "Keep edits across a delayed keyboard reset");
  await openPage(page);
  await page.getByTestId("browser-surface").click({ position: { x: 54, y: 94 } });
  const keyboard = page.getByTestId("browser-keyboard").locator("input");
  await expect(keyboard).toBeFocused();
  await keyboard.evaluate((field: HTMLInputElement) => {
    const { get } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!;
    Object.defineProperty(field, "value", {
      configurable: true, get,
      set() { field.dataset.reset = "deferred"; },
    });
  });
  await page.keyboard.insertText("hello");
  await expect(keyboard).toHaveAttribute("data-reset", "deferred");
  await keyboard.evaluate((field: HTMLInputElement) => field.setSelectionRange(field.value.length, field.value.length));
  await page.keyboard.press("Backspace");
  await page.keyboard.insertText("验");
  await keyboard.blur();
  await keyboard.focus();
  await keyboard.evaluate((field: HTMLInputElement) => {
    Reflect.deleteProperty(field, "value");
    field.setSelectionRange(field.value.length, field.value.length);
  });
  await page.keyboard.insertText("证");
  await pickButton(page, "hell验证");
});

test("browser input forwards only committed compositions and preserves repeated text", async ({ page, startChat }) => {
  const inserted: string[] = [];
  page.on("websocket", (socket) => {
    if (!socket.url().includes("/s1-dev/socket")) return;
    socket.on("framesent", ({ payload }) => {
      const { op, params } = JSON.parse(String(payload));
      if (op === "browser.act" && params.action.type === "text") inserted.push(params.action.text);
    });
  });
  await startChat("attach", "Compose in the browser");
  await openPage(page);
  await page.getByTestId("browser-surface").click({ position: { x: 54, y: 94 } });
  const keyboard = page.getByTestId("browser-keyboard").locator("input");
  await expect(keyboard).toBeFocused();
  const cdp = await page.context().newCDPSession(page);
  const compose = (text: string) => cdp.send("Input.imeSetComposition", {
    text, selectionStart: text.length, selectionEnd: text.length,
  });
  await compose("cancel");
  await compose("");
  await compose("z");
  await compose("zhong");
  await cdp.send("Input.insertText", { text: "中" });
  await expect(keyboard).not.toHaveValue(/中/);
  await page.keyboard.insertText("中");
  await page.keyboard.type("aa");
  await page.keyboard.insertText("🙂");
  await pickButton(page, "中中aa🙂");
  expect(inserted.join("")).toBe("中中aa🙂");
});

test("one comment keeps colored inline picks, text order, undo and separate screenshots", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Compare two elements");
  await openPage(page);
  await pickButton(page, "Click me");
  const note = id("browser-note");
  const size = (await note.boundingBox())!;
  expect(size.width).toBe(320);
  expect(size.height).toBeLessThanOrEqual(76);
  await page.keyboard.insertText("Align ");
  await expect(note).toContainText("Align");
  await id("browser-surface").click({ position: { x: 68, y: 232 } });
  await expect(id("browser-chip-2")).toHaveAttribute("aria-label", "button · Prompt");
  await expect(id("browser-selected-2")).toBeVisible();
  const color = (key: string) => id(key).evaluate(el => getComputedStyle(el).backgroundColor);
  expect(await color("browser-selected-1")).not.toBe(await color("browser-selected-2"));
  expect(await color("browser-chip-1")).not.toBe(await color("browser-chip-2"));
  await page.keyboard.press("Backspace");
  await expect(id("browser-selected-2")).toHaveCount(0);
  await expect(id("browser-chip-2")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(id("browser-chip-2")).toBeVisible();
  await expect(id("browser-selected-2")).toBeVisible();
  await page.keyboard.insertText("同高");
  await expect(note).toContainText("同高");
  await page.keyboard.press("Enter");
  await expect(note).toBeHidden();
  const body = page.locator('[data-testid^="bubble-text-"]').filter({ hasText: "同高" });
  await expect(body).toContainText("Align");
  await expect(body.getByTestId("selection-context-chip")).toHaveText(["1.1 · button", "1.2 · button"]);
  await expect(id("conversation")).toContainText("selection-1.1.png");
  await expect(id("conversation")).toContainText("selection-1.2.png");
  const shots = id("conversation").locator('[data-testid^="attachments-"][data-testid$="-image"] img');
  await expect(shots).toHaveCount(2);
  await expect(shots.first()).toHaveCSS("object-fit", "contain");
  await expect(id("browser-pin-1")).toHaveCount(0);
  await expect(id("browser-pick-border")).toHaveCount(0);
  await id("close-workbench").click();
});

async function delayFirstSelection(page: Page) {
  const held = Promise.withResolvers<() => void>();
  let hold = true;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const host = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (hold && op === "browser.inspect" && params.capture) {
        hold = false;
        held.resolve(() => host.send(data));
      } else host.send(data);
    });
  });
  return held;
}

test("a delayed inspection keeps subsequent picks in the order they were made", async ({ page, startChat }) => {
  const held = await delayFirstSelection(page);
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Pick across latency");
  await openPage(page);
  await id("browser-annotate").click();
  await expect(id("browser-done")).toBeVisible();
  const surface = id("browser-surface");
  await surface.click({ position: { x: 54, y: 33 } });
  const release = await held.promise;
  await surface.click({ position: { x: 48, y: 256 } });
  release();
  await expect(id("browser-chip-1")).toHaveAttribute("aria-label", "button · Click me");
  await expect(id("browser-chip-2")).toHaveAttribute("aria-label", "button · Prompt");
  await expect(id("browser-note-input").locator("textarea")).toBeFocused();
  await page.keyboard.insertText("Keep both");
  await expect(id("browser-note")).toContainText("Keep both");
  await surface.click({ position: { x: 54, y: 33 } });
  await expect(id("browser-chip-1")).toHaveCount(0);
  await expect(id("browser-chip-2")).toBeVisible();
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await id("close-workbench").click();
});

test("canceling a delayed pick cannot insert it into the next annotation", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  const held = await delayFirstSelection(page);
  await startChat("attach", "Cancel a pending screenshot");
  await openPage(page);
  await id("browser-annotate").click();
  await expect(id("browser-surface")).toBeFocused();
  await id("browser-surface").click({ position: { x: 54, y: 33 } });
  const release = await held.promise;
  await page.keyboard.press("Escape");
  await expect(id("browser-annotate")).toBeVisible();
  await id("browser-annotate").click();
  await expect(id("browser-done")).toBeVisible();
  await id("browser-surface").click({ position: { x: 32, y: 232 } });
  release();
  await expect(id("browser-chip-1")).toHaveAttribute("aria-label", "button · Prompt");
  await expect(id("browser-chip-2")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(id("browser-note")).toHaveCount(0);
  await id("browser-done").click();
  await id("close-workbench").click();
});

test("adjusting the selection before a click captures the displayed ancestor", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Pick a button around a label");
  await openPage(page, "anchors");
  await id("browser-annotate").click();
  await expect(id("browser-surface")).toBeFocused();
  const position = { x: 88, y: 290 };
  await id("browser-surface").hover({ position });
  await expect(id("browser-selection-label")).toHaveText("span .text");
  await page.keyboard.press("ArrowUp");
  await expect(id("browser-selection-label")).toHaveText("button #save");
  await id("browser-surface").click({ position });
  await expect(id("browser-chip-1")).toHaveText("button");
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await id("close-workbench").click();
});

test("batch pins reopen comments and the review list can edit, renumber and clear", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Revisit a batch");
  await openPage(page);
  await pickButton(page, "Click me");
  await page.keyboard.insertText("Spacing");
  await id("browser-note-batch").click();
  await expect(id("browser-note-batch")).toBeChecked();
  await id("browser-note-submit").click();
  const first = id("browser-pin-1");
  await expect(first).toHaveText("1");
  await expect(id("browser-selected-1")).toHaveCount(0);
  await expect(id("browser-note-count")).toHaveText("1");
  expect((await first.boundingBox())!.width).toBeLessThanOrEqual(28);
  await id("browser-surface").click({ position: { x: 68, y: 232 } });
  await expect(id("browser-note-input").locator("textarea")).toBeFocused();
  await page.keyboard.insertText("Color");
  await expect(id("browser-note")).toContainText("Color");
  await page.keyboard.press("Enter");
  await expect(id("browser-note-count")).toHaveText("2");
  await expect(id("browser-pin-2")).toBeVisible();
  await first.click();
  await expect(id("browser-note")).toContainText("Spacing");
  await expect(id("browser-note-input").locator("textarea")).toBeFocused();
  await page.keyboard.insertText(" revised");
  await expect(id("browser-note")).toContainText("Spacing revised");
  await id("browser-note-submit").click();
  await expect(id("browser-note")).toHaveCount(0);
  await expect(id("browser-note-count")).toHaveText("2");
  await id("browser-pending").click();
  await expect(id("browser-edit-list")).toContainText("2 edits");
  await expect(id("browser-note-thumbnail")).toHaveCount(2);
  await expect(id("browser-edit-1")).toContainText("Spacing revised");
  await id("browser-edit-2").click();
  await expect(id("browser-note")).toContainText("Color");
  await page.keyboard.press("Escape");
  await expect(id("browser-note")).toHaveCount(0);
  await id("browser-pending").click();
  await id("browser-edit-1").hover();
  await id("browser-remove-1").click();
  await expect(id("browser-edit-1")).toContainText("Color");
  await expect(id("browser-note-count")).toHaveText("1");
  await expect(id("browser-pin-2")).toHaveCount(0);
  await id("browser-notes-clear").click();
  await expect(id("browser-pending")).toHaveCount(0);
  await expect(first).toHaveCount(0);
  await id("browser-done").click();
  await expect(id("browser-annotate")).toBeVisible();
  await id("close-workbench").click();
});

test("annotation shortcuts adjust the target, let Space operate the page and preserve pin alignment", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Use the page during review");
  await openPage(page, "anchors");
  const surface = id("browser-surface");
  const point = { x: 96, y: 292 };
  await id("browser-annotate").click();
  await expect(id("browser-pick-border")).toBeVisible();
  await expect(surface).toBeFocused();
  await surface.hover({ position: point });
  await expect(id("browser-selection-label")).toContainText("span");
  await page.keyboard.press("ArrowUp");
  await expect(id("browser-selection-label")).toContainText("button");
  await page.keyboard.press("ArrowDown");
  await expect(id("browser-selection-label")).toContainText("span");
  await page.keyboard.down("Space");
  await expect(id("browser-toolbar")).toContainText("Release Space");
  await expect(id("browser-selection")).toHaveCount(0);
  await surface.click({ position: point });
  await expect(browserTabs(page)).toContainText("Interacted");
  await page.keyboard.up("Space");
  await expect(id("browser-toolbar")).toContainText("Hold Space");
  await surface.click({ position: point });
  await expect(id("browser-chip-1")).toHaveText("span");
  await id("browser-note-input").locator("textarea").fill("Check alignment");
  await id("browser-note-batch").click();
  await id("browser-note-submit").click();
  const pin = id("browser-pin-1");
  await expect(pin).toBeVisible();
  const start = (await pin.boundingBox())!;
  await expect(surface).toBeFocused();
  await page.keyboard.down("Space");
  await expect(id("browser-toolbar")).toContainText("Release Space");
  await surface.hover({ position: { x: 380, y: 400 } });
  await page.mouse.wheel(0, 108);
  await expect(browserTabs(page)).toContainText("Scrolled");
  await page.keyboard.up("Space");
  await expect(pin).toBeVisible();
  await expect(pin.locator("..")).toHaveCSS("top", `${Math.round(start.y - (await surface.boundingBox())!.y) - 108}px`);
  await page.keyboard.press("Escape");
  await expect(id("browser-pick-border")).toBeHidden();
  await expect(id("browser-panel")).toBeVisible();
  await id("browser-pending").click();
  await id("browser-notes-clear").click();
  await expect(id("browser-send-all")).toBeHidden();
  await id("close-workbench").click();
});

test("a page still loading at the previous size does not briefly accept keyboard focus", async ({ page, startChat }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.event?.page?.title === "Over Next page") {
        frame.event.page.loading = true;
        route.send(JSON.stringify(frame));
      } else route.send(data);
    });
  });
  await startChat("attach", "Keep the keyboard on the current viewport");
  await openPage(page, "preview-loading");
  await page.getByTestId("browser-surface").hover({ position: { x: 60, y: 170 } });
  await expect(page.getByTestId("browser-refresh")).toHaveAccessibleName("Stop loading");
  const stage = page.getByTestId("browser-stage");
  const height = (await stage.boundingBox())!.height;
  await page.setViewportSize({ width: 1200, height: 700 });
  await expect(stage).toHaveCSS("height", `${height - 100}px`);
  await expect(page.getByTestId("browser-keyboard")).toHaveCount(0);
});

test("a narrow panel annotates the current page frame without stretching the last desktop frame", async ({ page, baseURL, startChat }) => {
  const stale = Promise.withResolvers<void>();
  const resized = Promise.withResolvers<() => void>();
  let hold = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let heldFrame: string | Buffer | undefined;
    let resizeId: string | undefined;
    const deferred: (string | Buffer)[] = [];
    server.onMessage(data => {
      const frame = JSON.parse(String(data));
      if (resizeId && frame.id === resizeId) {
        route.send(data);
        resized.resolve(() => {
          resizeId = undefined;
          for (const packet of deferred) route.send(packet);
        });
      } else if (resizeId && (frame.event?.type === "page" || frame.event?.type === "paint")) {
        deferred.push(data);
      } else if (hold && frame.event?.type === "paint") {
        heldFrame = data;
        stale.resolve();
      } else route.send(data);
    });
    route.onMessage(data => {
      const frame = JSON.parse(String(data));
      if (frame.op === "browser.attach" && heldFrame) {
        hold = false;
        route.send(heldFrame);
        heldFrame = undefined;
      }
      if (frame.op === "browser.act" && frame.params.action.type === "resize" && frame.params.action.width === 390) {
        resizeId = frame.id;
      }
      server.send(data);
    });
  });
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Resize before picking");
  const { threadId } = await activeThread(page, baseURL!);
  await openPage(page, "anchors");
  const surface = id("browser-surface");
  hold = true;
  await surface.click({ position: { x: 68, y: 280 } });
  await stale.promise;
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(surface).toHaveCSS("width", "390px");
  const publish = await resized.promise;
  const list = await call<{ tabs: { width: number; height: number }[] }>(baseURL!, "browser.list", { thread_id: threadId });
  const live = list.result!.tabs[0]!;
  expect(live.width).toBe(390);
  await expect(id("browser-annotate")).toBeDisabled();
  publish();
  await expect(id("browser-annotate")).toBeEnabled();
  await id("browser-annotate").click();
  await expect(id("browser-done")).toBeVisible();
  await expect(surface).toBeFocused();
  const frame = await surface.evaluate((el) => {
    const image = el.querySelector("img")!;
    const box = el.getBoundingClientRect();
    return [box.width, box.height, image.naturalWidth, image.naturalHeight];
  });
  expect(frame).toEqual([live.width, live.height, live.width, live.height]);
  await surface.click({ position: { x: 72, y: 300 } });
  await expect(id("browser-chip-1")).toHaveText("span");
  await expect(id("browser-selected-1")).toHaveCSS("width", "200px");
  const editor = (await id("browser-note").boundingBox())!;
  expect(editor.x).toBeGreaterThanOrEqual(8);
  expect(editor.x + editor.width).toBeLessThanOrEqual(382);
  await id("browser-note-input").locator("textarea").fill("Narrow note");
  await id("browser-note-batch").click();
  await id("browser-note-submit").click();
  await id("browser-pending").click();
  await expect(id("browser-edit-1")).toBeInViewport();
  await id("browser-notes-clear").click();
  await id("browser-done").click();
  await id("close-workbench").click();
  await page.setViewportSize({ width: 1200, height: 800 });
});

test("intentional annotation line breaks survive sending and replay", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Two lines in a comment");
  await openPage(page);
  await pickButton(page, "Click me");
  await page.keyboard.insertText("Above");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.insertText("Below");
  await expect(id("browser-note-input")).toContainText("Below");
  await page.keyboard.press("ControlOrMeta+Enter");
  const body = page.locator('[data-testid^="bubble-text-"]').filter({ hasText: "Below" });
  await expect(body).toHaveCSS("height", "48px");
  await expect(id("conversation")).toContainText("selection-1.png");
  await page.reload();
  await expect(body).toContainText("Above");
  await expect(body).toHaveCSS("height", "48px");
});

test("a pointer move between two wheel events preserves the entire scroll distance", async ({ page, startChat }) => {
  await startChat("attach", "Trackpad scroll");
  await openPage(page, "motion");
  const surface = page.getByTestId("browser-surface");
  await surface.evaluate((node) => {
    const rect = node.getBoundingClientRect();
    const point = { bubbles: true, cancelable: true, clientX: rect.left + 85, clientY: rect.top + 50 };
    node.dispatchEvent(new WheelEvent("wheel", { ...point, deltaY: 37 }));
    node.dispatchEvent(new PointerEvent("pointermove", { ...point, pointerType: "mouse" }));
    node.dispatchEvent(new MouseEvent("mousemove", point));
    node.dispatchEvent(new WheelEvent("wheel", { ...point, deltaY: 28 }));
  });
  await expect(browserTabs(page)).toContainText("Moved 65");
  await page.getByTestId("close-workbench").click();
});

test("a native dropdown exposes its choices and updates the page title", async ({ page, startChat }) => {
  await startChat("attach", "Select language");
  await openPage(page);
  await page.getByTestId("browser-surface").click({ position: { x: 85, y: 364 } });
  await expect(page.getByTestId("browser-option-1")).toBeDisabled();
  await expect(page.getByTestId("browser-option-2")).toContainText("中文");
  await expect(page.getByTestId("browser-option-3")).toHaveCount(0);
  await page.getByTestId("browser-option-2").click();
  await expect(browserTabs(page)).toContainText("中文");
  await page.getByTestId("close-workbench").click();
});

test("reconnecting during manual control restores the painted page without replaying input", async ({ page, startChat }) => {
  const events: string[] = [];
  const clicks: string[] = [];
  const host = await hostThatLeaves(page, ({ op, params }) => {
    if (op === "browser.attach") events.push(String(params.tab_id));
    const action = params.action as { type: string; phase: string } | undefined;
    if (op === "browser.act" && action?.type === "pointer" && action.phase === "down") clicks.push(String(params.tab_id));
  });
  const id = (key: string) => page.getByTestId(key);
  await startChat("attach", "Resume a shared browser");
  await openPage(page);
  await id("browser-more").click();
  await id("browser-claim").click();
  await expect(id("browser-release")).toBeVisible();
  await expect(id("browser-keyboard")).toBeAttached();
  await id("browser-surface").click({ position: { x: 45, y: 26 } });
  await pickButton(page, "Clicked");
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await host.leave();
  await expect(id("browser-status")).toContainText("Connection lost. Input is paused.");
  await expect(id("browser-annotate")).toBeDisabled();
  host.comeBack();
  await expect(id("browser-keyboard")).toBeAttached({ timeout: 18000 });
  await expect(id("browser-release")).toHaveCount(0);
  await pickButton(page, "Clicked");
  expect(events.length).toBeGreaterThan(1);
  expect([...new Set(events)]).toEqual(clicks);
  await id("browser-note-dismiss").click();
  await id("close-workbench").click();
});

test("a chat server suggestion, prompt, diagnostics and batch selection all use the visible tab", async ({ page, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("browser", `Review probe=${url}`);
  await expect(id("conversation")).toContainText("Open preview");
  await id("details-browser").click();
  await id("browser-server-0").click();
  await expectPage(page);
  await id("browser-surface").click({ position: { x: 46, y: 228 } });
  const input = id("browser-prompt").locator("input");
  await expect(input).toHaveValue("Guest");
  await input.fill("测试账号");
  await id("browser-alert-accept").click();
  await expect(input).toHaveCount(0);
  await id("browser-devtools").click();
  await expect(id("browser-diagnostics")).toContainText("preview ready");
  await id("browser-network").click();
  await expect(id("browser-diagnostics")).toContainText(new URL(url).host);
  await id("browser-hide-tools").click();
  await expect(id("browser-keyboard")).toBeAttached();
  await pickButton(page, "Click me");
  await id("browser-note-batch").click();
  await id("browser-note-input").locator("textarea").fill("First note");
  await id("browser-note-input").locator("textarea").press("Enter");
  await expect(id("browser-send-all")).toBeVisible();
  await expect(id("browser-pin-1")).toHaveText("1");
  await expect(id("browser-selection")).toHaveCount(0);
  await id("browser-surface").click({ position: { x: 46, y: 228 } });
  await expect(id("browser-chip-1")).toHaveAttribute("aria-label", "button · 测试账号");
  await id("browser-note-input").locator("textarea").fill("Second note");
  await id("browser-note-submit").click();
  await expect(id("browser-note")).toHaveCount(0);
  await id("browser-send-all").click();
  await expect(id("conversation")).toContainText("First note");
  await expect(id("conversation")).toContainText("Second note");
  await expect(id("conversation")).toContainText("selection-2.png");
  await id("close-workbench").click();
  await id("selection-context-chip").filter({ visible: true }).last().click();
  await expect(id("selection-context-preview")).toContainText("260 × 68");
  await id("browser-reference").click();
  await expectPage(page);
  await id("close-workbench").click();
});

async function completedPreviewLink(page: Page) {
  const answer = page.getByTestId("conversation").getByTestId("answer-row").filter({ has: page.getByTestId("copy-answer") });
  const link = answer.getByRole("link", { name: "Open preview", exact: true });
  await expect(link).toBeVisible({ timeout: 15000 });
  return link;
}

test("agent links and an automatic preview use one shared page across reload", async ({ page, baseURL, startChat }) => {
  const id = (key: string) => page.getByTestId(key);
  await startChat("browser", `open probe=${url}`);
  const preview = await completedPreviewLink(page);
  await expect(id("browser-mini")).toBeVisible({ timeout: 12000 });
  await preview.click();
  await expectPage(page);
  const { threadId } = await activeThread(page, baseURL!);
  const list = async () => (await call<{ tabs: { tab_id: string; url: string }[] }>(baseURL!, "browser.list", { thread_id: threadId })).result!.tabs;
  const tabs = await list();
  expect(tabs.map(tab => tab.url)).toEqual([url]);
  await id("browser-surface").click({ position: { x: 74, y: 36 } });
  await pickButton(page, "Clicked");
  await id("browser-note-dismiss").click();
  await id("browser-done").click();
  await page.reload();
  await expect(id("conversation")).toContainText("Open preview");
  if (!await id("browser-panel").isVisible()) await id("details-browser").click();
  await expectPage(page);
  await pickButton(page, "Clicked");
  expect((await list()).map(tab => tab.tab_id)).toEqual(tabs.map(tab => tab.tab_id));
  await id("browser-note-dismiss").click();
  await id("close-workbench").click();
});

test("the paired host owns its loopback page and its stream", async ({ page, baseURL }) => {
  page.setDefaultTimeout(15000);
  const peer = await startPeer();
  const socket = connect(peer.socket);
  try {
    await once(socket, "connect");
    const host = framedSession((data: Buffer) => socket.write(data));
    socket.on("data", host.receive);
    const request = (op: string, params: object = {}) =>
      test.step(`Paired host: ${op}`, () => host.call(op, params), { timeout: 15000 });
    await request("hello", { version: { major: 1, minor: 0 }, client_name: "browser-test", client_version: "0" });
    await request("settings.update", { browser: { kind: "link_target", target: "system" } });
    await test.step("Pair the configured host and select the test agent", () => newChatOn(page, peer, "browser"), { timeout: 20000 });
    const title = `Remote probe=${url}`;
    const input = page.getByTestId("new-input");
    await input.locator("textarea").fill(title);
    await expect(input).toContainText(title);
    await expect(page.getByTestId("new-send")).toBeEnabled();
    await page.getByTestId("new-send").click();
    const preview = await completedPreviewLink(page);
    await expect(preview).not.toHaveAttribute("href", url);
    const outside = page.context().pages().length;
    await preview.click({ modifiers: ["Control"] });
    await expectPage(page);
    expect(page.context().pages().length).toBe(outside);
    const { threads } = await request("env.subscribe");
    const { thread_id } = threads.find((thread: { title: string }) => thread.title === title);
    const remote = await request("browser.list", { thread_id });
    expect(remote.tabs.some((tab: { url: string }) => tab.url === url)).toBe(true);
    const local = await test.step("Check the viewer has no local tab", () =>
      call<{ tabs: unknown[] }>(baseURL!, "browser.list", { thread_id }), { timeout: 15000 });
    expect(local.result?.tabs).toEqual([]);
    await page.getByTestId("browser-surface").click({ position: { x: 74, y: 36 } });
    await pickButton(page, "Clicked");
    await page.getByTestId("browser-note-dismiss").click();
    await page.getByTestId("browser-done").click();
    await expect(page.getByTestId("browser-done")).toBeHidden();
    await page.goto("about:blank");
    await request("browser.close", { thread_id, tab_id: remote.tabs[0].tab_id });
    expect((await request("browser.list", { thread_id })).tabs).toEqual([]);
  } finally {
    socket.destroy();
    await test.step("Stop the paired daemon", () => peer.stop(), { timeout: 15000 });
  }
});

if (process.env.S1_BROWSER_BENCH) {
  for (const scale of [1, 2]) {
    test.describe(`browser at ${scale}x`, () => {
      test.use({ deviceScaleFactor: scale });
      test("paint latency and scrolling", async ({ page, startChat }) => {
        await startChat("attach", `Measure preview ${scale}x`);
        await openPage(page, "measure");
        const surface = page.getByTestId("browser-surface");
        const samples = await page.evaluateHandle(() => {
          const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
          const times: number[] = [];
          const sources = new Set<string>();
          let started = 0, began = 0, frames = 0, stopped = 0;
          let done: (() => void) | undefined;
          const tick = (index: number) => new Promise<void>(resolve => {
            if (index < times.length || stopped) resolve();
            else done = resolve;
          });
          let click = false;
          const down = () => { started = performance.now(); click = true; };
          const loaded = (event: Event) => {
            const img = event.target;
            if (!(img instanceof HTMLImageElement) || !img.closest('[data-testid="browser-frame"]')) return;
            if (sources.has(img.currentSrc)) return;
            sources.add(img.currentSrc);
            ctx.drawImage(img, img.naturalWidth * .9, img.naturalHeight * .36, 1, 1, 0, 0, 1, 1);
            const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
            const now = performance.now();
            if (times.length < 30) {
              const right = times.length % 2 === 0 ? r < 20 && b > 230 : r > 230 && b < 20;
              if (!click || !right || g > 20) return;
              times.push(now - started);
              click = false;
              done?.();
            } else if (r < 20 && g < 20 && b < 20) {
              if (!began) began = now;
              frames++;
            } else if (r < 20 && g > 230 && b < 20 && began) {
              stopped = now;
              done?.();
            }
          };
          document.addEventListener("pointerdown", down, true);
          document.addEventListener("load", loaded, true);
          return { tick, finish() {
            document.removeEventListener("pointerdown", down, true);
            document.removeEventListener("load", loaded, true);
            times.sort((a,b) => a-b);
            return { count: times.length, p50: times[14], p95: times[28], slowest: times[29], frames, fps: 1000 * frames / (stopped - began) };
          }};
        });
        await surface.scrollIntoViewIfNeeded();
        const bounds = await surface.boundingBox();
        if (!bounds) throw new Error("missing browser surface");
        for (let i=0; i<31; i++) {
          await page.mouse.click(bounds.x + 54, bounds.y + (i === 30 ? 102 : 36));
          await samples.evaluate((sample, index) => sample.tick(index), i);
        }
        const result = await samples.evaluate(sample => sample.finish());
        console.log("pointerdown to decoded UI frame", scale, result);
        expect(result.count).toBe(30);
        expect(result.frames).toBeGreaterThan(1);
        await page.getByTestId("close-workbench").click();
      });
    });
  }
}

test.describe("High-density browser surfaces", () => {
  test.use({ deviceScaleFactor: 2 });
  test("switching between independent tabs keeps their pages actionable", async ({ page, startChat }) => {
    const title = "Open a few tabs";
    const id = (key: string) => page.getByTestId(key);
    await startChat("attach", title);
    await openPage(page, "preview-0");
    const tabs = browserTabs(page);
    const follow = async (label: string, y: number) => {
      await expect(id("browser-refresh")).toHaveAccessibleName("Reload");
      await expect(tabs.last()).toContainText("Browser fixture");
      await expect(id("browser-keyboard")).toBeAttached();
      const position = { x: 60, y };
      await id("browser-surface").hover({ position });
      await expect(tabs.last()).toContainText(`Over ${label}`);
      await id("browser-surface").click({ position });
    };
    await follow("Popup", 306);
    await expect(tabs).toHaveCount(2);
    await expect(id("browser-location")).toContainText("/next");
    await expect(tabs.last()).toContainText("Next page");
    await tabs.last().click({ button: "right" });
    await id("tab-menu-close").click();
    await expect(tabs).toHaveCount(1);
    await expect(id("browser-location")).toHaveAccessibleName(`${url}preview-0`);
    for (let index = 1; index <= 8; index++) {
      await id("workbench-add-trigger").click();
      await id("add-browser").click();
      const input = id("browser-address").locator("input");
      await expect(input).toBeVisible();
      await input.fill(`${url}preview-${index}`);
      await input.press("Enter");
      await expect(id("browser-location")).toContainText(`/preview-${index}`);
      await expect(tabs).toHaveCount(index + 1);
      await follow("Next page", 170);
      await expect(id("browser-location")).toContainText("/next");
      await expect(tabs.last()).toContainText("Next page");
      await expect(id("browser-refresh")).toHaveAccessibleName("Reload");
      await expect(id("browser-keyboard")).toBeAttached();
      await expect(id("browser-back")).toBeEnabled();
      await id("browser-back").click();
      await expect(id("browser-location")).toContainText(`/preview-${index}`);
      await expect(id("browser-forward")).toBeEnabled();
      await expect(id("browser-keyboard")).toBeAttached();
    }
    await tabs.first().click();
    await expect(id("browser-location")).toHaveAccessibleName(`${url}preview-0`);
    await expect(id("browser-keyboard")).toBeAttached();
    await page.reload();
    await expect(id("conversation")).toContainText(title);
    await id("details-browser").click();
    await expect(tabs).toHaveCount(9);
    await tabs.first().click();
    await expect(id("browser-location")).toHaveAccessibleName(`${url}preview-0`);
    await expect(id("browser-keyboard")).toBeAttached();
    await id("close-workbench").click();
  });
});
