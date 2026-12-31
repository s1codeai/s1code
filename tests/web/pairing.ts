import { expect, type Page } from "@playwright/test";
import type { Peer } from "./daemon";
import { chooseScenario } from "./scenarios";

export const deviceName = "s1code in a browser";

export async function openLinkWay(page: Page) {
  await page.getByTestId("add-machine-way-link").click();
  return page.getByTestId("add-machine-link").locator("input");
}

export async function addWithLink(page: Page, link: string) {
  const input = await openLinkWay(page);
  await input.fill(link);
  await page.getByTestId("add-machine-submit").click();
  await expect(page.getByTestId("add-machine-ready")).toBeVisible();
}

export async function pairFromMachines(page: Page, link: string) {
  await page.getByTestId("machines-add").click();
  await addWithLink(page, link);
  await closeAddMachine(page);
}

export async function closeAddMachine(page: Page) {
  await page.getByTestId("add-machine-dismiss").click();
  await expect(page.getByTestId("add-machine")).toHaveCount(0);
}

export async function pairInSettings(page: Page, link: string) {
  await openMachines(page);
  await pairFromMachines(page, link);
  await page.getByTestId("settings-back").click();
}

export async function startOnPairedMachine(page: Page) {
  await page.getByTestId("new-project-menu").hover();
  await page.getByTestId("new-project-clear").click();
  await page.getByTestId("new-project-menu").click();
  await page.getByTestId(/^new-run-on-(?!local$)/).click();
  await expect(page.getByTestId("new-project-picker")).toHaveCount(0);
}

export async function newChatOn(page: Page, peer: Peer, scenario: string) {
  await page.goto("/");
  const { href, origin } = peer.invitation();
  await pairInSettings(page, href);
  await page.getByTestId("nav-new").click();
  await startOnPairedMachine(page);
  await chooseScenario(page, scenario);
  return origin;
}

export async function openMachines(page: Page) {
  await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByTestId("settings-nav-machines").click();
}

export async function openDevices(page: Page) {
  const row = page.getByTestId("sharing-devices");
  await expect(row).toContainText("device");
  if (await row.getAttribute("aria-expanded") === "false") await row.click();
  await expect(row).toHaveAttribute("aria-expanded", "true");
}

export async function connectedTo(page: Page, host: string) {
  const socket = await page.waitForEvent("websocket", (candidate) => new URL(candidate.url()).host === host);
  await socket.waitForEvent("framereceived");
  return socket;
}
