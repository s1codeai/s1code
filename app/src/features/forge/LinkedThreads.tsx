import { computed } from "nsh";
import { t } from "nsh/i18n";
import { linkedForgeThreads } from "../../store/forge";
import { allThreads, environments } from "../../store/session";
import type { ForgeListKind, ForgeTargetView } from "../../store/types";
import { openThread } from "../../store/selection";
import { threadTitle } from "../../shared/names";
import { tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { linkIssue, unlinkIssue } from "../../store/threads";
import { canManageLinks } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { pressedSlot } from "../../ui/failure";
import { report } from "../../shared/feedback";
import { MenuItem, SubMenu } from "../../ui/Menu";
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
    <Button label={String(props.count)} accessibilityLabel={t("forge.linkedThreads", { count: props.count })} icon="chat"
      testID="forge-open-thread" onPress={() => openSearch(props.url)} />
  </If>;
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

const linkedIn = (thread: ThreadView, url: string) => thread.issues.some((link) => link.url.toLowerCase() === url.toLowerCase());

export function IssueLinkItem(props: { thread: ThreadView; url: string }) {
  return <MenuItem label={linkedIn(props.thread, props.url) ? t("issue.unlink") : t("issue.link")} testID="issue-link-toggle"
    disabled={!canManageLinks(props.thread)} onSelect={() => void changeIssueLink(props.thread, props.url)} />;
}

export function IssueLinkMenu(props: { candidates: ThreadView[]; url: string }) {
  const toggle = task((thread: ThreadView) => changeIssueLink(thread, props.url));
  return <If when={props.candidates.length}>
    <SubMenu label={t("review.linkToThread")} testID="issue-link-menu">
      <Each of={props.candidates} key={(thread) => thread.threadId}>
        {(thread) => <MenuItem label={threadTitle(thread())} checkable checked={linkedIn(thread(), props.url)} disabled={toggle.busy()} onSelect={() => void toggle(thread())} />}
      </Each>
    </SubMenu>
  </If>;
}

type LinkedThread = ReturnType<ReturnType<typeof useLinkedForgeThreads>>[number];

export function OpenLinkedChat(props: { linked: LinkedThread[]; quiet: boolean; url: string }) {
  const several = () => props.linked.length > 1;
  const open = () => {
    const [only] = props.linked;
    if (several()) openSearch(props.url);
    else if (only) openThread(only.id, only.envId);
  };
  return <Button variant={props.quiet ? "outline" : "solid"} icon="chat" label={several() ? tn("review.openChats", props.linked.length) : t("review.openChat")} labels={[t("review.openChat"), tn("review.openChats", 9)]}
    testID="forge-open-thread" onPress={open} />;
}
