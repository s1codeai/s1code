import { expect, test, type Page } from "@playwright/test";
import { activeThread, openSeededThread } from "./checkout";
import { clickAndWaitForHistory } from "./scenarios";
import { preload } from "../../app/src/features/workbench/browser/inject";

test("the web client never offers or subscribes to a remote screen", async ({ page }) => {
  const received: string[] = [];
  page.on("websocket", (ws) => ws.on("framesent", ({ payload }) => {
    if (typeof payload !== "string" || !payload.startsWith("{")) return;
    const { op } = JSON.parse(payload);
    if (op?.startsWith("browser.") || op?.startsWith("preview.")) received.push(op);
  }));
  await openSeededThread(page);
  await expect(page.getByTestId("details-terminal")).toBeVisible();
  await expect(page.getByTestId("details-browser")).toHaveCount(0);
  await page.getByTestId("toggle-workbench").click();
  await expect(page.getByTestId("launch-terminal")).toBeVisible();
  await expect(page.getByTestId("launch-browser")).toHaveCount(0);
  expect(received).toEqual([]);
});

test("browser settings persist named agent profiles and project overrides", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  const { project } = await activeThread(page, baseURL!);
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  const access = id("setting-browser-access");
  await expect(access).toBeChecked();
  await id("settings-nav-projects").click();
  await id(`workspace-${project.project_id}`).click();
  await id("project-setting-add").click();
  await clickAndWaitForHistory(id("project-setting-add-browser"));
  const own = id("project-setting-browser");
  await expect(own).toHaveText("On");
  await own.click();
  await clickAndWaitForHistory(id("project-setting-browser-off"));
  await expect(own).toHaveText("Off");
  await id("project-setting-browser-remove").click();
  await expect(own).toHaveCount(0);
  await id("settings-nav-browser").click();
  await expect(access).toBeChecked();
  await id("setting-browser-profile").click();
  await id("browser-profile-add").click();
  await id("browser-editor-input").locator("input").fill("Staging");
  await clickAndWaitForHistory(id("browser-editor-save"));
  const staging = page.getByTestId(/^settings-page-browser/).getByText("Staging", { exact: true });
  await expect(staging).toBeVisible();
  await page.reload();
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  await id("setting-browser-profile").click();
  await expect(staging).toBeVisible();
  await page.getByTestId(/^browser-profile-[0-9A-Z]{26}$/).click();
  await id("browser-profile-remove").click();
  await id("confirm-accept").click();
  await expect(staging).toHaveCount(0);
});

test("agent browser sources are explicit, removable and keep the connected browser warning visible", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  const source = id("setting-browser-source");
  await expect(source).toContainText("Automatic");
  await expect(id("setting-browser-links")).toHaveCount(0);
  const choose = async (option: string) => {
    await source.click();
    await id(`setting-browser-source-${option}`).click();
  };
  await choose("managed");
  await expect(source).toContainText("Built-in");
  await expect(id("browser-runtime-action")).toContainText("Download");
  await choose("connected");
  await expect(id("browser-connection-risk")).toContainText("every site signed in");
  await expect.poll(() => id("setting-browser-source-failed").count()).toBe(0);
  const entry = id("browser-source-input").locator("input");
  await entry.fill("http://example.org:9222");
  await id("browser-test").click();
  await expect(id("browser-editor-error")).toContainText("loopback");
  await id("dialog-close").click();
  await expect(id("browser-source-dialog")).toBeHidden();
  await expect(source).toContainText("Built-in");
  await choose("executable");
  await entry.fill("/missing/browser");
  await id("browser-source-save").click();
  await expect(source).toContainText("Executable path");
  await expect(id("settings-page-browser")).toContainText("full path");
  await id("setting-browser-access").click();
  await expect(id("setting-browser-access")).not.toBeChecked();
  await page.reload();
  await id("nav-settings").click();
  await id("settings-nav-browser").click();
  await expect(id("setting-browser-access")).not.toBeChecked();
  await id("setting-browser-access").click();
  await expect(source).toContainText("Executable path");
  await choose("automatic");
  await expect(source).toContainText("Automatic");
  await expect(id("setting-browser-access")).toBeChecked();
});

type Panel = {
  update(options: object): void;
  logs(): void;
  style(zoom: number, appearance: string): void;
  capture(hidden: boolean): void;
};

declare global {
  interface Window {
    __s1Panel: Panel;
    inbox: { type: string; hit: Record<string, unknown>; lines: { text: string }[] }[];
  }
}

async function documentWithTools(page: Page) {
  await page.addInitScript(() => {
    window.inbox = [];
    Object.assign(window, { nsh: { postMessage(raw: string) { window.inbox.push(JSON.parse(raw)); } } });
  });
  await page.addInitScript({ content: preload({ "8080": 51800 }) });
  await page.route("http://localhost:53000/**", route => route.fulfill({
    contentType: "text/html",
    body: `<!doctype html><html><head><title>Sample</title>
      <style>body{margin:0;height:2000px}button{width:210px;height:90px;display:block}span{display:block;height:54px}
      input{display:block}#fixed{position:fixed;right:0;top:0}</style></head>
      <body><button id="save" onclick="document.title='Activated'"><span>Save as draft</span></button>
      <input type="password" value="secret-value"><input id="name">
      <div id="root"></div><a href="/other" target="_blank">Another page</a>
      <button id="fixed">Fixed</button>
      <script>document.getElementById("root").attachShadow({mode:"open"}).innerHTML='<button id="inner">Shadow</button>'; console.log("Ready")</script></body></html>`,
  }));
  await page.goto("http://localhost:53000/");
  await expect(page.locator("#save")).toBeVisible();
}

async function picking(page: Page, enabled: boolean) {
  await page.evaluate(picking => window.__s1Panel.update({ picking, marks: [], colors: ["blue", "teal"], routes: { "8080": 51800 } }), enabled);
}

test("same-document routing reports the current path and history without reloading the page", async ({ page }) => {
  await documentWithTools(page);
  await page.locator("#name").fill("Draft");
  const route = await page.evaluate(async () => {
    history.pushState({}, "", "/post/7");
    history.replaceState({}, "", "/post/7/edit#body");
    document.title = "Edit post";
    await new Promise(requestAnimationFrame);
    return window.inbox.findLast(e => e.type === "history");
  });
  expect(route).toMatchObject({ url: "http://localhost:53000/post/7/edit#body", title: "Edit post", back: true });
  await page.goBack();
  await expect(page).toHaveURL("http://localhost:53000/");
  const previous = await page.evaluate(async () => {
    await new Promise(requestAnimationFrame);
    return window.inbox.findLast(e => e.type === "history");
  });
  expect(previous).toMatchObject({ url: "http://localhost:53000/", forward: true });
  await expect(page.locator("#name")).toHaveValue("Draft");
});

test("page input stays local and the picker targets ancestors, clipped regions, shadow roots and private fields", async ({ page }) => {
  await documentWithTools(page);
  await page.locator("#name").fill("中文 input");
  await expect(page.locator("#name")).toHaveValue("中文 input");
  await picking(page, true);
  const label = page.locator("#save span");
  await label.hover();
  await page.keyboard.press("ArrowUp");
  await page.mouse.down();
  await page.mouse.up();
  await expect(page).toHaveTitle("Sample");
  const selections = () => page.evaluate(() => window.inbox.filter(e => e.type === "selection").map(e => e.hit));
  await expect.poll(() => selections()).toEqual([expect.objectContaining({ tag: "button", name: "Save as draft", selector: "#save", ancestor: 1 })]);
  await page.locator("[type=password]").click();
  await page.locator("#inner").click();
  await page.locator("#fixed").click();
  const hits = await selections();
  expect(hits[1]).toMatchObject({ tag: "input", name: "" });
  expect(JSON.stringify(hits)).not.toContain("secret-value");
  expect(hits[2]).toMatchObject({ selector: "#inner" });
  expect(hits[3]).toMatchObject({ fixed: true });
  await page.mouse.move(600, 170);
  await page.mouse.down();
  await page.mouse.move(320, 100);
  await page.mouse.up();
  await expect.poll(async () => (await selections()).at(-1)).toMatchObject({ tag: "region", rect: { x: 320, y: 100, width: 280, height: 70 } });
  await page.keyboard.down("Space");
  await label.click();
  await page.keyboard.up("Space");
  await expect(page).toHaveTitle("Activated");
  await expect.poll(() => selections()).toHaveLength(5);
  await picking(page, false);
  await page.getByText("Another page").click();
  await expect(page).toHaveURL("http://localhost:53000/other");
});

test("the injected page routes occupied API and HMR ports and reports bounded console and network logs", async ({ page }) => {
  await page.routeWebSocket("ws://localhost:51800/socket", socket => socket.onMessage(() => socket.send("ready")));
  await documentWithTools(page);
  await page.route("http://localhost:51800/**", route => route.fulfill({ headers: { "access-control-allow-origin": "*" }, body: "API" }));
  const seen = await page.evaluate(async () => {
    const response = await fetch("http://localhost:8080/data?token=private");
    const body = await response.text();
    const xhr = new XMLHttpRequest();
    const reply = new Promise<string>((resolve, reject) => { xhr.onload = () => resolve(xhr.responseText); xhr.onerror = () => reject(new Error("XHR failed")); });
    xhr.open("GET", "http://localhost:8080/more");
    xhr.send();
    const socket = new WebSocket("ws://localhost:8080/socket");
    const message = new Promise<string>((resolve, reject) => {
      socket.onmessage = event => resolve(event.data);
      socket.onerror = () => reject(new Error("Socket failed " + socket.url));
      socket.onopen = () => socket.send("ping");
    });
    const result = [body, await reply, await message];
    socket.close();
    window.__s1Panel.logs();
    return { result, logs: window.inbox.at(-1)?.lines };
  });
  expect(seen.result).toEqual(["API", "API", "ready"]);
  expect(seen.logs).toEqual(expect.arrayContaining([
    expect.objectContaining({ text: "Ready" }),
    expect.objectContaining({ text: "200 http://localhost:8080/data" }),
    expect.objectContaining({ text: "200 http://localhost:8080/more" }),
  ]));
  expect(JSON.stringify(seen.logs)).not.toContain("private");
  await page.locator("#name").fill("Keep this draft");
  await page.route("http://localhost:51801/**", route => route.fulfill({ headers: { "access-control-allow-origin": "*" }, body: "New API" }));
  const next = await page.evaluate(async () => {
    window.__s1Panel.update({ picking: false, marks: [], colors: ["blue"], routes: { 8080: 51801 } });
    return (await fetch("http://localhost:8080/data")).text();
  });
  expect(next).toBe("New API");
  await expect(page.locator("#name")).toHaveValue("Keep this draft");
});

test("a pending annotation follows its target through scrolling and can be picked for editing", async ({ page }) => {
  await documentWithTools(page);
  await page.evaluate(() => {
    window.__s1Panel.update({
      picking: true, colors: ["blue"], routes: null,
      marks: [{ rect: { x: 150, y: 400, width: 170, height: 65 }, sx: 0, sy: 0, fixed: false,
        x: 160, y: 415, label: "1", tint: 0, index: 0, edit: false }],
    });
    return new Promise<void>(resolve => {
      window.addEventListener("scroll", () => resolve(), { once: true });
      window.scrollTo(0, 200);
    });
  });
  await page.mouse.click(160, 215);
  await expect.poll(() => page.evaluate(() => window.inbox.filter(e => e.type === "revise"))).toEqual([{ type: "revise", index: 0 }]);
});
