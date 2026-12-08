import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { openIssue } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { isOnline, threadOf } from "../../store/session";
import { linkIssue, unlinkIssue } from "../../store/threads";
import type { IssueFailure, ThreadIssueView, ThreadRef, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { TextField } from "../../ui/TextField";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

const target = signal<ThreadRef | null>(null);

export function showIssues(thread: ThreadRef) {
  target.set({ envId: thread.envId, threadId: thread.threadId });
}

const issueErrors: Record<IssueFailure, () => string> = {
  reference: () => t("issue.invalidUrl"),
  tracker: () => t("issue.noTracker"),
  readOnly: () => t("issue.readOnly"),
  state: () => t("issue.unknownState"),
  closedReason: () => t("issue.closedReason"),
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("prThread.unauthenticated"),
  rateLimited: () => t("issue.rateLimited"),
  notFound: () => t("issue.notFound"),
  disconnected: () => t("pr.offline"),
  failed: () => t("issue.failed"),
};

export function issueError(error: IssueFailure) {
  return issueErrors[error]();
}

export function IssueChip(props: { thread: ThreadView }) {
  return (
    <If when={props.thread.issues[0]}>
      {(issue) => (
        <Pressable shape="chip" testID="thread-issue-chip" label={t("issue.open")}
          onPress={() => openIssue(props.thread, issue())}>
          <View class="flex-row items-center gap-1.5">
            <Icon name="info" size={14} tone="3" />
            <Txt size="small" tone="2">{props.thread.issues.length === 1
              ? issue().displayKey : t("issue.count", { count: props.thread.issues.length })}</Txt>
          </View>
        </Pressable>
      )}
    </If>
  );
}

export function IssueDetailsRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  return (
    <Pressable shape="row" label={t("issue.open")} testID="details-issue-row"
      onPress={() => openIssue(props.thread, props.issue)}>
      <View class="h-8 min-w-0 flex-row items-center gap-2 px-2.5">
        <Icon name="info" size={14} tone="3" />
        <Txt grow shrink lines={1} tone="2">{props.issue.title}</Txt>
        <Txt size="small" tone="3">{props.issue.displayKey}</Txt>
      </View>
    </Pressable>
  );
}

function ManageIssues(props: { thread: ThreadView }) {
  const url = signal("");
  const error = signal<IssueFailure | null>(null);
  const writable = () => isOnline(props.thread.envId) && !props.thread.archived;
  const update = task(async (issue?: ThreadIssueView) => {
    const value = url().trim();
    if (!writable() || (!issue && !value)) return;
    error.set(null);
    try {
      const result = issue ? await unlinkIssue(props.thread, issue) : await linkIssue(props.thread, value);
      error.set(result.error ?? null);
      if (!result.error && !issue) url.set("");
    } catch {
      error.set("failed");
    }
  });
  return (
    <Dialog open title={t("issue.manage")} description={t("issue.manageDescription")} closeLabel={t("common.close")} testID="thread-issue-dialog"
      onOpen={() => {}} onOpenChange={(open) => { if (!open) target.set(null); }}
      actions={
        <>
          <Button variant="outline" label={t("common.cancel")} disabled={update.busy()} onPress={() => target.set(null)} />
          <Button variant="solid" label={t("issue.link")} testID="thread-issue-link"
            busy={update.busy()} disabled={!writable() || update.busy() || !url().trim()} onPress={() => void update()} />
        </>
      }>
      <If when={props.thread.issues.length > 0}>
        <View class="overflow-hidden rounded-lg border border-line-1">
      <Each of={props.thread.issues} key={(issue) => issue.url}>
        {(issue, index) => (
          <View class="min-w-0 flex-row items-center gap-2 py-2 pl-3 pr-1.5" classList={{ "border-t border-line-1": index() > 0 }} testID="thread-issue-row">
            <Pressable shape="fill" label={t("issue.open")} onPress={() => {
              openThread(props.thread.threadId, props.thread.envId);
              openIssue(props.thread, issue());
              target.set(null);
            }}>
              <View class="min-w-0 flex-1 gap-0.5">
                <Txt lines={1} weight="medium">{issue().title}</Txt>
                <Txt lines={1} tone="3" size="small">{issue().key.scope} {issue().displayKey}</Txt>
              </View>
            </Pressable>
            <Button label={t("issue.unlink")} disabled={!writable() || update.busy()} testID="thread-issue-unlink"
              onPress={() => void update(issue())} />
          </View>
        )}
      </Each>
        </View>
      </If>
      <TextField value={url()} testID="thread-issue-url" label={t("issue.url")} placeholder={t("issue.url")} width="full" autoFocus
        disabled={!writable() || update.busy()} submitOnly onEdit={url.set} onCommit={() => void update()} />
      <If when={error()}>{(reason) => <Txt size="small" tone="destructive">{issueError(reason())}</Txt>}</If>
    </Dialog>
  );
}

export function IssueDialogHost() {
  const thread = () => {
    const ref = target();
    return ref ? threadOf(ref.threadId, ref.envId) : undefined;
  };
  return <If when={thread()}>{(live) => <ManageIssues thread={live()} />}</If>;
}
