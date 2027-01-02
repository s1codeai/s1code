import { t } from "nsh/i18n";
import type { WatchBlock, WatchKind, WatchView } from "../../store/types";
import { siteOf } from "./feed";

type Kind = { outside: boolean; title: (watch: WatchView) => string };

const kinds: Record<WatchKind, Kind> = {
  findings: { outside: false, title: () => t("watch.findings") },
  daily: { outside: false, title: () => t("watch.daily") },
  repository: { outside: false, title: (watch) => watch.repository ?? t("watch.repository") },
  upstream: { outside: true, title: () => t("watch.upstream") },
  peer: { outside: true, title: (watch) => watch.repository ?? "" },
  packages: { outside: true, title: () => t("watch.packages") },
  newcomers: { outside: true, title: () => t("watch.newcomers") },
  discussions: { outside: true, title: () => "Hacker News" },
  feed: { outside: true, title: (watch) => siteOf(watch.address ?? "") },
  online: { outside: true, title: () => t("watch.online") },
};

export const watchTitle = (watch: WatchView): string => kinds[watch.kind].title(watch);

const blocks: Record<WatchBlock, () => string> = {
  noModel: () => t("watch.blocked.noModel"),
  signIn: () => t("watch.blocked.signIn"),
  unavailable: () => t("watch.blocked.unavailable"),
};
export const blockedText = (block: WatchBlock) => blocks[block]();

export function outsideBlock(watches: WatchView[]): WatchBlock | undefined {
  const looking = watches.filter((watch) => watch.enabled && kinds[watch.kind].outside);
  const found = looking.flatMap((watch) => watch.blocked ?? []);
  return found.find((block) => block !== "unavailable") ?? (found.length === looking.length ? found[0] : undefined);
}
