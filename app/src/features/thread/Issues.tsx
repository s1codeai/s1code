import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import { openIssue, openWorkbench } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { canManageLinks, threadOf } from "../../store/session";
import { linkIssue } from "../../store/threads";
import type { IssueFailure, ThreadRef, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Dialog } from "../../ui/Dialog";
import { failureSlot } from "../../ui/failure";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { rowShell } from "../../ui/styles";
import { TextField } from "../../ui/TextField";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { issueThing, LinkMenu } from "../forge/LinkItems";
import { unlinkIssueWithUndo } from "./unlink";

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
  disconnected: () => t("failure.disconnected"),
  failed: () => t("issue.failed"),
};

export function issueError(error: IssueFailure) {
  return issueErrors[error]();
}

export function IssueChip(props: { thread: ThreadView }) {
  return (
    <If when={props.thread.issues[0]}>
      {(issue) => <LinkMenu disabled={props.thread.issues.length > 1} thing={issueThing(issue())} thread={props.thread} open={() => openIssue(props.thread, issue())} trigger={
        <Pressable shape="chip" testID="thread-issue-chip" label={t("workbench.linked")}
          onPress={() => openWorkbench("linked")}>
          <View class="flex-row items-center gap-1.5">
            <Icon name="info" size={14} tone="3" />
            <Txt size="small" tone="2">{props.thread.issues.length === 1
              ? issue().displayKey : t("issue.count", { count: props.thread.issues.length })}</Txt>
          </View>
        </Pressable>
      } />}
    </If>
  );
}

function ManageIssues(props: { thread: ThreadView }) {
  const url = signal("");
  const error = signal<IssueFailure | null>(null);
  const errorText = () => {
    const reason = error();
    return errorStatus(reason ? issueError(reason) : null);
  };
  const slot = failureSlot();
  const writable = () => canManageLinks(props.thread);
  const canLink = () => writable() && url().trim() !== "";
  const link = async () => {
    if (!canLink()) return;
    const typed = url().trim();
    url.set("");
    error.set(null);
    const { error: refused } = await linkIssue(props.thread, typed).catch(() => ({ error: "failed" as const }));
    if (!refused) return;
    if (!slot.live()) return report({ ok: false }, () => issueError(refused), null);
    if (!url()) url.set(typed);
    error.set(refused);
  };
  return (
    <Dialog open title={t("issue.manage")} dismissLabel={t("common.done")} testID="thread-issue-dialog"
      onOpenChange={(open) => { if (!open) target.set(null); }}
      onSubmit={() => void link()}
      actions={
        <Button variant="solid" label={t("issue.link")} testID="thread-issue-link" keys="enter" disabled={!canLink()} onPress={() => void link()} />
      }>
      <If when={props.thread.issues.length > 0}>
        <View class="-mx-2">
      <Each of={props.thread.issues} key={(issue) => issue.url}>
        {(issue) => (
          <View class={`gap-1 py-1 pl-2 pr-1 ${rowShell}`} testID="thread-issue-row">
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
            <ControlRow height={28} spacing="mixed">
              <Button label={t("issue.unlink")} disabled={!writable()} testID="thread-issue-unlink" onPress={() => void unlinkIssueWithUndo(props.thread, issue())} />
            </ControlRow>
          </View>
        )}
      </Each>
        </View>
      </If>
      <View class="min-w-0 gap-1">
        <View class="min-w-0 flex-row">
          <TextField value={url()} testID="thread-issue-url" label={t("issue.url")} placeholder={t("issue.url")} width="full" autoFocus
            disabled={!writable()} submitOnly onEdit={url.set} onCommit={() => void link()} />
        </View>
        <StatusLine reserve status={errorText()} multiline={isNarrow()} />
      </View>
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
