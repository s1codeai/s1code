import { t } from "nsh/i18n";
import type { WatchKind, WatchView } from "../../store/types";

const titles: Record<WatchKind, (watch: WatchView) => string> = {
  findings: () => t("watch.findings"),
  daily: () => t("watch.daily"),
  repository: (watch) => watch.repository ?? t("watch.repository"),
  upstream: () => t("watch.upstream"),
  peer: (watch) => watch.repository ?? "",
};

export const watchTitle = (watch: WatchView): string => titles[watch.kind](watch);
