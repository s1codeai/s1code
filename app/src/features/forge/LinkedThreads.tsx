import { computed } from "nsh";
import { t } from "nsh/i18n";
import { linkedForgeThreads } from "../../store/forge";
import { allThreads, environments } from "../../store/session";
import type { ForgeListKind, ForgeTargetView } from "../../store/types";
import { task } from "../../lib/reactive";
import { linkIssue, unlinkIssue } from "../../store/threads";
import { canManageLinks } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { pressedSlot } from "../../ui/failure";
import { report } from "../../shared/feedback";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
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
    <Button size="small" label={String(props.count)} accessibilityLabel={t("forge.linkedThreads", { count: props.count })} icon="chat"
      testID="forge-open-thread" onPress={() => openSearch(props.url)} />
  </If>;
}

export function IssueLinkButton(props: { thread: ThreadView; url: string }) {
  const issue = () => props.thread.issues.find((link) => link.url.toLowerCase() === props.url.toLowerCase());
  const toggle = task(() => changeIssueLink(props.thread, props.url));
  return <IconButton icon={issue() ? "close" : "plus"} label={issue() ? t("issue.unlink") : t("issue.link")}
    testID="issue-link-toggle" disabled={!canManageLinks(props.thread) || toggle.busy()} onPress={() => void toggle()} tip />;
}

async function changeIssueLink(thread: ThreadView, url: string) {
  if (!canManageLinks(thread)) return;
  const slot = pressedSlot();
  const current = thread.issues.find((link) => link.url.toLowerCase() === url.toLowerCase());
  const result = await (current ? unlinkIssue(thread, current) : linkIssue(thread, url))
    .catch(() => ({ error: "failed" as const }));
  const error = result.error;
  if (error) report({ ok: false }, () => issueError(error), slot);
}

export function IssueLinkMenu(props: { candidates: ThreadView[]; url: string }) {
  const link = task((thread: ThreadView) => changeIssueLink(thread, props.url));
  return <If when={props.candidates.length}>
    <Menu label={t("issue.link")} align="end"
      trigger={<MenuIconTrigger icon="plus" label={t("issue.link")} testID="issue-link-menu" />}>
      <Each of={props.candidates} key={(thread) => thread.threadId}>
        {(thread) => <MenuItem label={thread().title} disabled={link.busy()} onSelect={() => void link(thread())} />}
      </Each>
    </Menu>
  </If>;
}
