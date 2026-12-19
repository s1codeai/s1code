import { openUrl } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../../shared/failures";
import { report } from "../../../shared/feedback";
import { pressedSlot } from "../../../ui/failure";
import { forwardPorts, nativeBrowser } from "../../../store/browser";
import { hasPermission, isOnline, LOCAL } from "../../../store/session";
import type { BrowserMapping, BrowserPorts, ThreadRef } from "../../../store/types";

export function loopbackLink(address: string) {
  const hostname = new URL(address).hostname.toLowerCase().replace(/\.$/, "");
  return hostname === "localhost" || hostname.endsWith(".localhost") || /^127\.[\d.]+$/.test(hostname)
    || hostname === "0.0.0.0" || hostname === "[::1]" || hostname === "[::]" || /^\[::ffff:7f[\da-f]{2}:[\da-f]{1,4}\]$/.test(hostname);
}

export const portOf = (url: URL) => Number(url.port || (url.protocol === "https:" ? 443 : 80));

export function mappedAddress(address: string, mappings: BrowserMapping[], reverse = false) {
  if (!loopbackLink(address)) return address;
  const url = new URL(address);
  const port = portOf(url);
  const mapping = mappings.find((item) => (reverse ? item.local : item.remote) === port);
  if (!mapping) return;
  if (!["localhost", "127.0.0.1", "[::1]"].includes(url.hostname)) url.hostname = "127.0.0.1";
  url.port = String(reverse ? mapping.remote : mapping.local);
  return url.href;
}

export function externalPorts(listen: typeof forwardPorts) {
  const active = new Map<string, () => void>();
  function release() {
    for (const stop of active.values()) stop();
    active.clear();
  }
  async function acquire(envId: string, address: string) {
    const port = portOf(new URL(address));
    const key = envId + "/" + port;
    const next = new Promise<BrowserPorts | undefined>((resolve) => {
      const stop = listen(envId, port, resolve);
      active.get(key)?.();
      active.set(key, () => { stop(); resolve(undefined); });
    });
    const lease = active.get(key);
    const ports = await next;
    if (!ports || !lease || active.get(key) !== lease) return;
    const url = mappedAddress(address, ports.mappings);
    if (!url || ports.error) {
      lease();
      active.delete(key);
      return { error: ports.error ?? "browserFailed" as const };
    }
    return { url };
  }
  return { acquire, release };
}

const external = externalPorts(forwardPorts);
export const releaseExternalPorts = external.release;

export function externalAllowed(thread: ThreadRef, address: string) {
  return thread.envId === LOCAL || !loopbackLink(address) || (nativeBrowser && hasPermission(thread.envId, "previewForward"));
}

export async function openExternal(address: string, thread?: ThreadRef) {
  if (!thread || thread.envId === LOCAL || !loopbackLink(address)) return void openUrl(address);
  if (!nativeBrowser) return report({ ok: false }, () => t("browser.desktopOnly"));
  if (!isOnline(thread.envId)) return report({ ok: false, code: "disconnected" });
  if (!externalAllowed(thread, address)) return report({ ok: false }, () => t("browser.forwardDenied"));
  const slot = pressedSlot();
  const result = await external.acquire(thread.envId, address);
  if (result?.url) void openUrl(result.url);
  else if (result?.error) report({ ok: false, code: result.error }, failureText, slot);
}
