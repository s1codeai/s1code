import { expect, type Page } from "@playwright/test";
import type { Peer } from "./daemon";
import { chooseScenario } from "./scenarios";

export async function pairFromEnvironments(page: Page, link: string) {
  await page.getByTestId("env-remote-add").click();
  const dialog = page.getByTestId("pair-dialog");
  await dialog.getByTestId("pair-link").locator("input").fill(link);
  await dialog.getByTestId("pair-continue").click();
  await expect(dialog.getByTestId("pair-preview")).toBeVisible();
  await dialog.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
  await dialog.getByTestId("pair-connect").click();
  await expect(dialog).toBeHidden();
}

export async function pairInSettings(page: Page, link: string) {
  await openEnvironments(page);
  await pairFromEnvironments(page, link);
  await page.getByTestId("settings-back").click();
}

export async function newChatOn(page: Page, peer: Peer, scenario: string) {
  await page.goto("/");
  const { href, origin } = peer.invitation();
  await pairInSettings(page, href);
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-project-menu").click();
  await page.getByTestId("new-no-workspace-place").click();
  await page.getByTestId(/^new-place-(?!local$)/).click();
  await chooseScenario(page, scenario);
  return origin;
}

export async function openEnvironments(page: Page) {
  await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByRole("button", { name: "Environments", exact: true }).click();
}

export async function connectedTo(page: Page, host: string) {
  const socket = await page.waitForEvent("websocket", (candidate) => new URL(candidate.url()).host === host);
  await socket.waitForEvent("framereceived");
  return socket;
}
