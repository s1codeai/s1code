import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { EventKind, PostEventView, PullPhase } from "../../store/types";
import { troubleText } from "./tasks";

const pulls: Record<PullPhase, (number: number) => string> = {
  draft: (number) => t("feed.event.pullDraft", { number }),
  open: (number) => t("feed.event.pullOpen", { number }),
  failing: (number) => t("feed.event.pullFailing", { number }),
  merged: (number) => t("feed.event.pullMerged", { number }),
  closed: (number) => t("feed.event.pullClosed", { number }),
};

const titles: Record<EventKind, (event: PostEventView) => string | undefined> = {
  pull: ({ phase, number }) => phase ? pulls[phase](number) : undefined,
  checks: ({ name, place }) => t("feed.event.checks", { workflow: name, branch: place ?? "" }),
  stuck: ({ name }) => t("feed.event.stuck", { title: name }),
  fixed: ({ place, version }) => version ? t("feed.event.fixedIn", { issue: place ?? "", version }) : t("feed.event.fixed", { issue: place ?? "" }),
  packages: ({ name, version, number }) => number ? tn("feed.event.packages", number, { name, version: version ?? "" }) : t("feed.event.package", { name, version: version ?? "" }),
};

export const eventTitle = (event: PostEventView): string | undefined => titles[event.kind](event);
export const eventText = ({ trouble }: PostEventView): string | undefined => trouble ? troubleText(trouble) : undefined;
