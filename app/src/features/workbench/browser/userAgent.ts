import type { OS } from "nsh";

type BrowserIdentity = (native: string, version: string | null | undefined) => string | undefined;

const safari: BrowserIdentity = (native, version) => {
  const release = version?.match(/^(\d+\.\d+)(?:\.\d+)*$/)?.[1];
  const webkit = native.match(/^(Mozilla\/5\.0 \((?:Macintosh|iPhone|iPad|iPod); [^)\r\n]+\) AppleWebKit\/(\d+(?:\.\d+)+) \(KHTML, like Gecko\))( Mobile\/[\w.]+)?$/);
  if (!release || !webkit) return;
  return `${webkit[1]} Version/${release}${webkit[3] ?? ""} Safari/${webkit[2]}`;
};

const chrome: BrowserIdentity = (native) => {
  if (!native.startsWith("Mozilla/5.0 (Linux; Android ")) return;
  const agent = native.replace(/; wv(\) AppleWebKit\/[\d.]+ \(KHTML, like Gecko\)) Version\/[\d.]+(?= Chrome\/\d)/, "$1");
  return agent === native ? undefined : agent;
};

export const browserIdentity: Record<OS, BrowserIdentity | null> = {
  macos: safari,
  ios: safari,
  android: chrome,
  windows: null,
  linux: null,
  web: null,
};
