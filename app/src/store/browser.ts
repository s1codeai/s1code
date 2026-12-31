import { platform, type WebViewRef } from "nsh";
import { Client } from "s1-native";
import { defaultEnvId, environmentOf, settingsIn } from "./session";
import { updateSettingsIn } from "./settings";
import type {
  BrowserAppearance, BrowserLinkTarget, BrowserNotice, BrowserPlace, BrowserPorts, BrowserSearch,
  BrowserRect, BrowserSource, BrowserTarget, BrowserViewport, ThreadRef,
} from "./types";

export const nativeBrowser = platform.os !== "web";
export const nativeSnapshots = platform.os === "macos";
export const safariVersion = () => Client.browserSafariVersion();
export const browserSnapshot = (view: WebViewRef, rect: BrowserRect) => Client.browserSnapshot(view, rect);
export const browserOptions = (view: WebViewRef, zoom: number, appearance: BrowserAppearance, refresh = false) =>
  Client.browserOptions(view, zoom, appearance, refresh);

type BrowserPatch =
  | { kind: "agent_access"; enabled: boolean }
  | { kind: "project_access"; project_id: string; enabled: boolean | null }
  | { kind: "add_profile"; name: string }
  | { kind: "rename_profile"; id: string; name: string }
  | { kind: "default_profile" | "remove_profile"; id: string }
  | { kind: "link_target"; target: BrowserLinkTarget }
  | { kind: "search"; engine: BrowserSearch; url?: string }
  | { kind: "viewport"; viewport: BrowserViewport }
  | { kind: "appearance"; appearance: BrowserAppearance }
  | { kind: "zoom"; zoom: number }
  | { kind: "source"; source: BrowserSource; value?: string };

export function saveBrowserSettings(envId: string, patch: BrowserPatch) {
  return updateSettingsIn(envId, { browser: patch.kind === "search" ? { ...patch, engine: patch.engine.toLowerCase() } : patch });
}

export function supportsBrowser(envId: string) {
  return environmentOf(envId) !== undefined && Client.supportsBrowser(envId);
}

export const personalBrowser = () => settingsIn(defaultEnvId()).browser;
export const validBrowserSource = (kind: "connected" | "executable", value: string) => Client.validBrowserSource(kind, value);
export const browserAddress = (address: string) => Client.browserAddress(defaultEnvId(), address);
type RuntimeAction = { action: "status" | "install" | "remove" } | { action: "test"; endpoint: string };
export const browserRuntime = (env: string, action: RuntimeAction) => Client.browserRuntime(env, JSON.stringify(action));
export const browserInspect = (place: BrowserPlace, width: number, height: number, data: string) =>
  Client.browserInspect(place, width, height, data);
export const listenBrowser = (ref: ThreadRef, receive: (notice: BrowserNotice) => void) =>
  Client.onBrowser(ref.envId, ref.threadId, receive);
export const forwardPorts = (env: string, port: number, receive: (ports: BrowserPorts) => void) =>
  Client.browserForward(env, port, receive);

export const sendBrowserNotes = (target: BrowserTarget, notes: import("./types").BrowserNoteInput[]) =>
  Client.browserNotes(target, notes, { freshContext: false });
