import { computed } from "nsh";
import { t } from "nsh/i18n";
import { linkedForgeThreads } from "../../store/forge";
import { allThreads, environments } from "../../store/session";
import type { ForgeListKind, ForgeTargetView } from "../../store/types";
import { task } from "../../lib/reactive";
import { linkIssue, unlinkIssue } from "../../store/threads";
import { canManageLinks } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { IconButton } from "../../ui/IconButton";
import { issueError } from "../thread/Issues";
import { Button } from "../../ui/Button";
import { openSearch } from "../search/SearchPalette";

export function useLinkedForgeThreads(kind: () => ForgeListKind, target: () => ForgeTargetView) {
  return computed(() => {
    allThreads();
    environments();
    return linkedForgeThreads(kind(), target());
  });
}

export function LinkedThreadsButton(props: { count: number; url: string }) {
  return <If when={props.count > 0}>
    <Button size="small" label={t("forge.linkedThreads", { count: props.count })} icon="chat"
      testID="forge-open-thread" onPress={() => openSearch(props.url)} />
  </If>;
}

export function IssueLinkButton(props: { thread: ThreadView; url: string }) {
  const issue = () => props.thread.issues.find((link) => link.url.toLowerCase() === props.url.toLowerCase());
  const toggle = task(async () => {
    if (!canManageLinks(props.thread)) return;
    const current = issue();
    const result = await (current ? unlinkIssue(props.thread, current) : linkIssue(props.thread, props.url))
      .catch(() => ({ error: "failed" as const }));
    const error = result.error;
    if (error) showToast(() => issueError(error), { tone: "error" });
  });
  return <IconButton icon={issue() ? "close" : "plus"} label={issue() ? t("issue.unlink") : t("issue.link")}
    testID="issue-link-toggle" disabled={!canManageLinks(props.thread) || toggle.busy()} onPress={() => void toggle()} tip />;
}
