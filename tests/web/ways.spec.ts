import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { mapRpcFrames } from "../connect/session.mjs";
import { changesTo } from "./changes";
import { startPeer, type Peer } from "./daemon";
import { openMachines, pairFromMachines } from "./pairing";

const wifi = "192.168.1.20:4100";
const cable = "10.0.0.20:4100";
const tailnet = "100.64.0.9:4100";
const addresses = [wifi, cable, tailnet];

type Endpoints = { directEndpoints?: object[]; direct_endpoints?: object[]; endpoints?: object[] };

const report = (value: Endpoints) => {
  const found = [["tailnet", tailnet], ["lan", cable], ["lan", wifi]] as const;
  if (value.endpoints) value.endpoints = found.map(([, host]) => ({ origin: `http://${host}`, state: "ready" }));
  else if (value.direct_endpoints) value.direct_endpoints = found.map(([kind, host]) => ({ kind, http_base_url: `http://${host}/` }));
  else if (value.directEndpoints) value.directEndpoints = found.map(([kind, host]) => ({ kind, httpBaseUrl: `http://${host}/` }));
  else return false;
  return true;
};

async function reportAddresses(page: Page, host: string) {
  await page.route("**/.well-known/s1/environment", async (route) => {
    const url = addresses.reduce((address, own) => address.replace(own, host), route.request().url());
    const response = await route.fetch({ url, maxRetries: 4 });
    const body = await response.json() as Endpoints;
    report(body);
    await route.fulfill({ response, json: body });
  });
  await page.routeWebSocket((url) => addresses.includes(url.host), (socket) => {
    socket.connectToServer().onMessage(mapRpcFrames((data: Buffer) => socket.send(data), (frame) => {
      const result = frame.result as Endpoints | undefined;
      return !!result && typeof result === "object" && report(result);
    }));
  });
}

const test = base.extend<{ ways: Ways }, { peer: Peer }>({
  peer: [async ({}, use) => {
    const peer = await startPeer();
    await use(peer);
    await peer.stop();
  }, { scope: "worker" }],
  launchOptions: [async ({ peer }, use) => {
    const { host } = peer.invitation();
    await use({ args: [`--host-resolver-rules=${addresses.map((address) => `MAP ${address} ${host}`).join(", ")}`] });
  }, { scope: "worker" }],
  ways: async ({ page, peer }, use) => use(await reachedTwoWays(page, peer)),
});

type Ways = Awaited<ReturnType<typeof reachedTwoWays>>;

async function reachedTwoWays(page: Page, peer: Peer) {
  const id = (key: string) => page.getByTestId(key);
  const invitation = peer.invitation();
  await reportAddresses(page, invitation.host);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await openMachines(page);
  await pairFromMachines(page, invitation.href.replace(invitation.host, wifi));
  await expect(id("way-lan")).toContainText("In use");
  await expect(id("way-tailnet")).toContainText("Ready");
  const envId = (await page.getByTestId(/^env-ways-/).getAttribute("data-testid"))!.slice("env-ways-".length);
  const order = async () => {
    const rows = [id("way-lan"), id("way-tailnet")];
    const tops = await Promise.all(rows.map(async (row) => ({ name: await row.getAttribute("data-testid"), y: (await row.boundingBox())!.y })));
    return tops.sort((a, b) => a.y - b.y).map(({ name }) => name);
  };
  return { id, order, status: `env-remote-status-${envId}`, node: `env-map-node-${envId}` };
}

const listOf = (ids: Record<string, string>) => ({
  order: [...document.querySelectorAll('[data-testid^="ways-grip-"]')].map((grip) => (grip as HTMLElement).dataset.testid!.replace("ways-grip-", "")).join(),
  status: document.querySelector(`[data-testid="${ids.status}"]`)?.textContent ?? "gone",
});

async function watchList(page: Page, status: string) {
  const seen = await changesTo(page, listOf, { status });
  return async (part: "order" | "status") => (await seen()).map((entry) => entry[part]).filter((entry, index, all) => entry !== all[index - 1]);
}

const middle = async (view: Locator) => {
  const box = (await view.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

test("dragging a connection to the top moves over to it without a break and is still so after a reload", async ({ page, ways }) => {
  const { id, order } = ways;
  await expect.poll(() => order()).toEqual(["way-lan", "way-tailnet"]);
  const shown = await watchList(page, ways.status);
  const from = await middle(id("ways-grip-tailnet"));
  const row = (await id("way-lan").boundingBox())!.height;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x, from.y - row, { steps: 8 });
  await expect.poll(order).toEqual(["way-tailnet", "way-lan"]);
  await expect(id("way-lan")).toContainText("In use");
  await page.mouse.up();
  await expect(id("way-tailnet")).toContainText("In use");
  await expect(id("way-lan")).toContainText("Ready");
  await expect.poll(() => order()).toEqual(["way-tailnet", "way-lan"]);
  await expect.poll(() => shown("order")).toEqual(["lan,tailnet", "tailnet,lan"]);
  await expect.poll(() => shown("status")).toEqual(["Connected · Local network", "Connected · Tailscale"]);

  await page.reload();
  await openMachines(page);
  await id(ways.node).click();
  await expect(id("way-tailnet")).toContainText("In use");
  await expect.poll(() => order()).toEqual(["way-tailnet", "way-lan"]);
});

test("a row can be dragged anywhere with the mouse, and a small slip does not move it", async ({ page, ways }) => {
  const { id, order } = ways;
  const row = (await id("way-tailnet").boundingBox())!;
  const at = { x: row.x + row.width / 2, y: row.y + row.height / 2 };
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await page.mouse.move(at.x, at.y - 3);
  await page.mouse.up();
  await expect.poll(() => order()).toEqual(["way-lan", "way-tailnet"]);
  await page.mouse.down();
  await page.mouse.move(at.x, at.y - row.height, { steps: 8 });
  await page.mouse.up();
  await expect(id("way-tailnet")).toContainText("In use");
  await expect.poll(() => order()).toEqual(["way-tailnet", "way-lan"]);
});

test("arrow keys and the menu move a connection too, and the handle keeps the focus", async ({ page, ways }) => {
  const { id, order } = ways;
  const grip = id("ways-grip-tailnet");
  const shown = await watchList(page, ways.status);
  await grip.focus();
  await page.keyboard.press("ArrowUp");
  await expect.poll(order).toEqual(["way-tailnet", "way-lan"]);
  await expect(grip).toBeFocused();
  await expect(id("way-tailnet")).toContainText("In use");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowDown");
  await expect.poll(order).toEqual(["way-lan", "way-tailnet"]);
  await expect(grip).toBeFocused();
  await expect(id("way-lan")).toContainText("In use");

  await id("way-tailnet").hover();
  await id("way-tailnet-menu").click();
  await expect(id("way-tailnet-first")).not.toBeChecked();
  await id("way-tailnet-first").click();
  await expect.poll(order).toEqual(["way-tailnet", "way-lan"]);
  await expect(id("way-tailnet")).toContainText("In use");
  await id("way-tailnet-menu").click();
  await expect(id("way-tailnet-first")).toBeChecked();
  await expect.poll(() => shown("order")).toEqual(["lan,tailnet", "tailnet,lan", "lan,tailnet", "tailnet,lan"]);
  await expect.poll(async () => (await shown("status")).every((text) => text.startsWith("Connected · "))).toBe(true);
});

test.describe("with a finger", () => {
  test.use({ hasTouch: true });

  test("the handle moves a connection and a swipe over a row scrolls the page", async ({ page, ways }) => {
    const { id, order } = ways;
    const finger = await page.context().newCDPSession(page);
    const swipe = async (from: { x: number; y: number }, by: number) => {
      const touch = async (type: string, y?: number) => {
        await finger.send("Input.dispatchTouchEvent", { type, touchPoints: y === undefined ? [] : [{ x: from.x, y }] } as never);
        await page.evaluate(() => new Promise((drawn) => requestAnimationFrame(drawn)));
      };
      await touch("touchStart", from.y);
      for (const part of [0.25, 0.5, 0.75, 1]) await touch("touchMove", from.y + by * part);
      await touch("touchEnd");
    };
    await page.setViewportSize({ width: 390, height: 700 });
    await expect.poll(async () => (await id("way-tailnet").boundingBox())?.width ?? 390).toBeLessThan(390);
    await id("way-tailnet").scrollIntoViewIfNeeded();
    const top = (await id("way-tailnet").boundingBox())!.y;
    const rested = page.evaluate(() => new Promise<void>((done) => document.addEventListener("scrollend", () => done(), { once: true, capture: true })));
    await swipe(await middle(id("way-tailnet")), -120);
    await rested;
    await expect.poll(async () => (await id("way-tailnet").boundingBox())?.y).toBeLessThan(top - 60);
    await expect.poll(() => order()).toEqual(["way-lan", "way-tailnet"]);

    const row = (await id("way-lan").boundingBox())!.height;
    const inList = async (view: Locator) => Math.round((await view.boundingBox())!.y - (await page.getByTestId(/^env-ways-/).boundingBox())!.y);
    const first = await inList(id("way-lan"));
    await swipe(await middle(id("ways-grip-tailnet")), -row);
    await expect.poll(order).toEqual(["way-tailnet", "way-lan"]);
    await expect(id("way-tailnet")).toContainText("In use");
    await expect.poll(() => inList(id("way-tailnet"))).toBe(first);
  });
});
