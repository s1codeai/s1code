import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { openThread } from "../../store/selection";
import { openPullRequest, openThreadPullRequests } from "../../shared/panes";
import { canManageLinks, threadOf } from "../../store/session";
import { linkPullRequest, unlinkPullRequest } from "../../store/threads";
import type { FailureCode, PullRequestView, ThreadRef, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Dialog } from "../../ui/Dialog";
import { IconButton } from "../../ui/IconButton";
import { rowShell } from "../../ui/styles";
import { TextField } from "../../ui/TextField";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { Swap } from "../../ui/motion";
import type { IconName } from "../../ui/icons";
import { LinkMenu, pullThing } from "../forge/LinkItems";

const target = signal<ThreadRef | null>(null);

export function showPullRequests(thread: ThreadRef) {
  target.set({ envId: thread.envId, threadId: thread.threadId });
}

export function PullRequestChip(props: { thread: ThreadView }) {
  const links = () => props.thread.pullRequests;
  return (
    <If when={links()[0]}>
      {(primary) => <LinkMenu disabled={links().length > 1} thing={pullThing(primary())} thread={props.thread} open={() => openThreadPullRequests(props.thread)} trigger={
        <Pressable shape="chip" testID="thread-pr-chip" label={links().length === 1 ? t("pr.openPanel") : t("pr.chipCount", { count: links().length })}
          onPress={() => openThreadPullRequests(props.thread)}>
          <View class="flex-row items-center gap-1.5">
            <Swap value={`${pullRequestIcon(primary())}:${pullRequestTone(primary())}`} identity={primary().url}>
              <Icon name={pullRequestIcon(primary())} size={14} tone={pullRequestTone(primary())} />
            </Swap>
            <Txt size="small" tone="2">{links().length === 1
              ? t("pr.number", { number: primary().number })
              : t("pr.chipCount", { count: links().length })}</Txt>
          </View>
        </Pressable>
      } />}
    </If>
  );
}

const stateLabels: Record<NonNullable<PullRequestView["state"]>, () => string> = {
  open: () => t("pr.open"),
  closed: () => t("pr.closed"),
  merged: () => t("pr.merged"),
};

export function prState(pr: Pick<PullRequestView, "state" | "isDraft">) {
  if (pr.state === "open" && pr.isDraft) return t("pr.draft");
  return pr.state ? stateLabels[pr.state]() : t("pr.unknown");
}

export function pullRequestIcon(pr: Pick<PullRequestView, "state">): Extract<IconName, "pull-request" | "merged" | "stop"> {
  if (pr.state === "merged") return "merged";
  return pr.state === "closed" ? "stop" : "pull-request";
}

export function pullRequestTone(pr: Pick<PullRequestView, "state" | "isDraft">): "success" | "destructive" | "merged" | "3" {
  if (pr.isDraft) return "3";
  if (pr.state === "open") return "success";
  if (pr.state === "closed") return "destructive";
  if (pr.state === "merged") return "merged";
  return "3";
}

function ManagePullRequests(props: { thread: ThreadView }) {
  const url = signal("");
  const busy = signal(false);
  const error = signal<FailureCode | null | undefined>(undefined);
  const errorText = () => {
    const code = error();
    if (code === undefined) return null;
    return errorStatus(code === "invalidParams" ? t("pr.invalidUrl") : failureText(code));
  };
  const writable = () => canManageLinks(props.thread);
  const canLink = () => writable() && !busy() && url().trim() !== "";
  async function update(pr?: PullRequestView) {
    if (!writable() || busy() || (!pr && !canLink())) return;
    busy.set(true);
    error.set(undefined);
    try {
      const result = pr
        ? await unlinkPullRequest(props.thread, pr)
        : await linkPullRequest(props.thread, url().trim());
      if (!result.ok) error.set(result.code ?? null);
      else if (!pr) url.set("");
    } catch {
      error.set(null);
    } finally {
      busy.set(false);
    }
  }
  return (
    <Dialog open title={t("pr.manage")} dismissLabel={t("common.done")} testID="thread-pr-dialog"
      onOpenChange={(open) => { if (!open) target.set(null); }}
      onSubmit={() => void update()}
      actions={
        <Button label={t("pr.link")} variant="solid" keys="enter" busy={busy()} disabled={!canLink()}
          testID="thread-pr-link" onPress={() => void update()} />
      }>
      <If when={props.thread.pullRequests.length > 0}>
        <View class="-mx-2">
      <Each of={props.thread.pullRequests} key={(pr) => pr.url}>
        {(pr) => (
          <View class={`gap-1 py-1 pl-2 pr-1 ${rowShell}`} testID="thread-pr-row">
            <Pressable shape="fill" label={t("pr.openPanel")} onPress={() => {
              openThread(props.thread.threadId, props.thread.envId);
              openPullRequest(props.thread, pr());
              target.set(null);
            }}>
              <View class="min-w-0 flex-1 gap-0.5">
                <Txt lines={1} weight="medium">{pr().title ?? t("pr.number", { number: pr().number })}</Txt>
                <Txt lines={1} tone="3" size="small">{t("pr.reference", {
                  repository: pr().repository, number: pr().number, state: prState(pr()),
                })}</Txt>
              </View>
            </Pressable>
            <ControlRow height={28} spacing="mixed">
              <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => void openUrl(pr().url)} />
              <Button label={t("pr.unlink")} disabled={!writable() || busy()} testID="thread-pr-unlink"
                onPress={() => void update(pr())} />
            </ControlRow>
          </View>
        )}
      </Each>
        </View>
      </If>
      <View class="min-w-0 gap-1">
        <View class="min-w-0 flex-row">
          <TextField value={url()} testID="thread-pr-url" label={t("pr.url")} placeholder={t("pr.url")} width="full" autoFocus
            disabled={!writable() || busy()} submitOnly onEdit={url.set} onCommit={() => void update()} />
        </View>
        <StatusLine reserve status={errorText()} multiline={isNarrow()} />
      </View>
    </Dialog>
  );
}

export function PullRequestDialogHost() {
  const thread = () => {
    const ref = target();
    return ref ? threadOf(ref.threadId, ref.envId) : undefined;
  };
  return <If when={thread()}>{(live) => <ManagePullRequests thread={live()} />}</If>;
}
