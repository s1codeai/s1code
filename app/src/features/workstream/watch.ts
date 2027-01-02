import { t } from "nsh/i18n";
import type { WatchBlock, WatchKind, WatchView } from "../../store/types";

const titles: Record<WatchKind, (watch: WatchView) => string> = {
  findings: () => t("watch.findings"),
  daily: () => t("watch.daily"),
  repository: (watch) => watch.repository ?? t("watch.repository"),
  upstream: () => t("watch.upstream"),
  peer: (watch) => watch.repository ?? "",
};

export const watchTitle = (watch: WatchView): string => titles[watch.kind](watch);

const blocks: Record<WatchBlock, () => string> = {
  noModel: () => t("watch.blocked.noModel"),
  signIn: () => t("watch.blocked.signIn"),
  unavailable: () => t("watch.blocked.unavailable"),
};
export const blockedText = (block: WatchBlock) => blocks[block]();
