import { pixelRatio } from "nsh";
import { Client } from "s1-native";
import { environmentOf, isOnline } from "./session";
import { updateSettingsIn } from "./settings";
import type {
  BrowserAppearance, BrowserLinkTarget, BrowserPageView, BrowserPoint, BrowserRect, BrowserSearch,
  BrowserTarget, BrowserUpdate, BrowserViewport, ThreadRef,
} from "./types";

type BrowserPatch =
  | { kind: "agent_access" | "floating_preview" | "show_keys" | "show_clicks"; enabled: boolean }
  | { kind: "project_access"; project_id: string; enabled: boolean | null }
  | { kind: "add_profile"; name: string }
  | { kind: "rename_profile"; id: string; name: string }
  | { kind: "default_profile" | "remove_profile"; id: string }
  | { kind: "link_target"; target: BrowserLinkTarget }
  | { kind: "search"; engine: BrowserSearch; url?: string }
  | { kind: "viewport"; viewport: BrowserViewport }
  | { kind: "appearance"; appearance: BrowserAppearance }
  | { kind: "zoom"; zoom: number }
  | { kind: "recording_fps"; fps: "30" | "60" };

export function saveBrowserSettings(envId: string, patch: BrowserPatch) {
  return updateSettingsIn(envId, { browser: patch.kind === "search" ? { ...patch, engine: patch.engine.toLowerCase() } : patch });
}

export function supportsBrowser(envId: string) {
  return environmentOf(envId) !== undefined && Client.supportsBrowser(envId);
}

export type BrowserAction =
  | { type: "navigate"; address: string }
  | { type: "history"; action: "back" | "forward" | "reload" | "hard_reload" | "stop" }
  | { type: "resize"; viewport: BrowserViewport; width: number; height: number; zoom: number }
  | { type: "appearance"; appearance: BrowserAppearance }
  | { type: "take_control" | "release" }
  | { type: "pointer"; point: BrowserPoint; phase: "move" | "down" | "up"; button: "none" | "left" | "right" | "middle"; buttons: number; count: number; modifiers: number }
  | { type: "wheel"; point: BrowserPoint; dx: number; dy: number; modifiers: number }
  | { type: "key"; key: string; code: string; modifiers: number; down: boolean }
  | { type: "text"; text: string }
  | { type: "dialog"; accept: boolean; text?: string }
  | { type: "copy"; cut: boolean }
  | { type: "choose"; token: string; index: number }
  | { type: "press"; key: string; modifiers: number }
  | { type: "record"; start: boolean };

export function browserTarget(envId: string, page: BrowserPageView): BrowserTarget {
  return { envId, threadId: page.threadId, tabId: page.tabId, generation: page.generation, document: page.document };
}

export const browserPixelRatio = () => Math.max(1, Math.min(2, Math.round(pixelRatio())));

export const browserOpen = (ref: ThreadRef, address: string, width: number, height: number, profile?: string) =>
  Client.browserOpen(ref.envId, ref.threadId, address, profile ?? null, Math.round(width), Math.round(height), browserPixelRatio());
export const browserList = (ref: ThreadRef) => Client.browserList(ref.envId, ref.threadId);
export const browserClose = (ref: ThreadRef, tabId: string) => Client.browserClose(ref.envId, ref.threadId, tabId);
export const browserAct = (target: BrowserTarget, action: BrowserAction) => Client.browserAct(target, JSON.stringify(action.type === "resize" ? { ...action, pixel_ratio: browserPixelRatio() } : action));
export const browserInspect = (target: BrowserTarget, point: BrowserPoint | null, region: BrowserRect | null, capture: boolean, ancestor = 0) =>
  Client.browserInspect(target, point, region, capture, ancestor);
export const browserLogs = (ref: ThreadRef, tabId: string) => Client.browserLogs(ref.envId, ref.threadId, tabId);

export function listenBrowser(ref: ThreadRef, tabId: string | null, receive: (update: BrowserUpdate) => void) {
  if (!isOnline(ref.envId) || !supportsBrowser(ref.envId)) return;
  return Client.onBrowser(ref.envId, ref.threadId, tabId, receive);
}

export const sendBrowserNotes = (target: BrowserTarget, notes: import("./types").BrowserNoteInput[]) =>
  Client.browserNotes(target, notes, { freshContext: false });
