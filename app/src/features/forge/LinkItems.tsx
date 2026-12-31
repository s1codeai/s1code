import { keymap, openUrl, untracked, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { CopyMenu, type CopyEntry } from "../../shared/CopyMenu";
import { copyText, reportAsync } from "../../shared/feedback";
import { canManageLinks, environmentOf } from "../../store/session";
import { linkPullRequest, watchPullRequest } from "../../store/threads";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { Kbd } from "../../ui/Kbd";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { unlinkIssueWithUndo, unlinkPullWithUndo } from "../thread/unlink";
import { changeIssueLink } from "./LinkedThreads";
import { sameLink } from "./targets";

export type ForgeThing = { kind: "pullRequest" | "issue"; url: string; number: string };
type ThingProps = { thing: ForgeThing; thread?: ThreadView; open?: () => void; closed?: boolean };

export const pullThing = (pr: { url: string; number: number }): ForgeThing => ({ kind: "pullRequest", url: pr.url, number: t("pr.number", { number: pr.number }) });
export const issueThing = (issue: Pick<ThreadIssueView, "url" | "displayKey">): ForgeThing => ({ kind: "issue", url: issue.url, number: issue.displayKey });

const checkoutCommand = (thing: ForgeThing) => `gh pr checkout ${thing.url}`;

export function bindCopyKeys(thing: () => ForgeThing) {
  keymap.bind("mod+shift+c", () => copyText(thing().url, "link"));
  keymap.bind("mod+shift+k", () => copyText(thing().number, "number"));
}

export const thingEntries = (thing: ForgeThing, keys = false): CopyEntry[] => [
  { what: "link", text: () => thing.url, trailing: keys ? <Kbd keys="mod+shift+c" /> : undefined },
  { what: "number", text: () => thing.number, trailing: keys ? <Kbd keys="mod+shift+k" /> : undefined },
  ...(thing.kind === "pullRequest" ? [{ what: "command" as const, text: () => checkoutCommand(thing) }] : []),
];

export function OpenOnHostItem(props: { url: string }) {
  return <MenuItem icon="external" label={t("pr.openOnGitHub")} testID="link-open-host" onSelect={() => void openUrl(props.url)} />;
}

export function WatchItem(props: { thread: ThreadView; pr: PullRequestView; closed: boolean }) {
  const available = () => environmentOf(props.thread.envId)?.watchPullRequests === true
    && (props.pr.watching || (!props.closed && props.thread.canWatchPullRequests));
  const enabled = () => available() && canManageLinks(props.thread);
  const toggle = task(async () => {
    if (enabled()) await reportAsync(watchPullRequest(props.thread, props.pr, !props.pr.watching));
  });
  return (
    <If when={untracked(available)}>
      <MenuItem icon="bell" label={t("pr.watch")} on={props.pr.watching} disabled={!enabled() || toggle.busy()} onSelect={() => void toggle()}
        testID="link-watch" />
    </If>
  );
}

export function UnlinkItem(props: { thread: ThreadView; link: PullRequestView | ThreadIssueView }) {
  const unlink = task(async () => {
    const { thread, link } = props;
    if (canManageLinks(thread)) await ("key" in link ? unlinkIssueWithUndo(thread, link) : unlinkPullWithUndo(thread, link));
  });
  return (
    <MenuItem icon="unlink" label={props.link.source === "stack" ? t("review.dismissStack") : t("pr.unlink")} testID="linked-unlink"
      disabled={!canManageLinks(props.thread) || unlink.busy()} onSelect={() => void unlink()} />
  );
}

export function LinkHereItem(props: { thread: ThreadView; thing: ForgeThing }) {
  const attach = task(async () => {
    const { thread, thing } = props;
    if (!canManageLinks(thread)) return;
    await (thing.kind === "issue" ? changeIssueLink(thread, thing.url) : reportAsync(linkPullRequest(thread, thing.url)));
  });
  return <MenuItem icon="link" label={t("menu.linkHere")} testID="link-attach" disabled={!canManageLinks(props.thread) || attach.busy()} onSelect={() => void attach()} />;
}

export function LinkItems(props: ThingProps) {
  const { thing, thread } = untracked(() => ({ thing: props.thing, thread: props.thread }));
  const found = <T extends { url: string }>(links: T[] | undefined) => links?.find((link) => sameLink(link.url, thing.url));
  const pull = () => found(props.thread?.pullRequests);
  const { pr, issue } = untracked(() => ({ pr: thing.kind === "pullRequest" ? pull() : undefined, issue: thing.kind === "issue" ? found(thread?.issues) : undefined }));
  const link = pr ?? issue;
  const linkable = untracked(() => (thread && !link && canManageLinks(thread) ? thread : undefined));
  return (
    <>
      <If when={props.open}>
        {(open) => <MenuItem icon={thing.kind === "issue" ? "info" : "pull-request"} label={t("files.open")} testID="link-open" onSelect={() => open()()} />}
      </If>
      <OpenOnHostItem url={thing.url} />
      <MenuSeparator />
      <If when={thread && pr}>
        {(linked) => <If when={thread}>{(owner) => <WatchItem thread={owner()} pr={pull() ?? linked()} closed={props.closed ?? (linked().state === "closed" || linked().state === "merged")} />}</If>}
      </If>
      <CopyMenu entries={thingEntries(thing)} />
      <If when={thread && link}>
        {(linked) => <If when={thread}>{(owner) => <UnlinkItem thread={owner()} link={linked()} />}</If>}
      </If>
      <If when={linkable}>{(owner) => <LinkHereItem thread={owner()} thing={thing} />}</If>
    </>
  );
}

export function LinkMenu(props: ThingProps & { trigger: JSX.Element; disabled?: boolean }) {
  return <ContextMenu trigger={props.trigger} disabled={props.disabled}><LinkItems thing={props.thing} thread={props.thread} open={props.open} closed={props.closed} /></ContextMenu>;
}
