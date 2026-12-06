import { effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { rootOf, type ThreadView } from "../../store/client";
import {
  gitActionInfo, gitCommit, gitCommitMessage, gitDiff, gitPull, gitPush,
  type GitActionInfoView, type GitActionView, type GitDiffFileView, type GitQuickAction,
} from "../../store/workbench";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import type { IconName } from "../../ui/icons";
import { SplitRow } from "./SplitRow";
import { Checkbox } from "../../ui/Checkbox";
import { Txt } from "../../ui/Txt";
import { askConfirm } from "../shell/confirm";
import { failureText } from "../shell/failures";
import { showToast } from "../../ui/Toast";
import { refreshGit } from "./git";
import { shortPath, shortRef } from "../shell/names";

function errorText(result: GitActionView): string {
  switch (result.reason) {
    case "no_remote":
      return t("git.action.error.noRemote");
    case "push_rejected_by_remote":
      return t("git.action.error.pushRejected");
    case "push_rejected_non_fast_forward":
      return t("git.action.error.nonFastForward");
    case "authentication_failed":
      return t("git.action.error.authentication");
    case "host_key_unverified":
      return t("git.action.error.hostKey");
    case "remote_unreachable":
      return t("git.action.error.remote");
    case "index_locked":
      return t("git.action.error.indexLocked");
    case "nothing_to_commit":
      return t("git.action.error.noChanges");
    case "branch_changed":
      return t("git.action.error.branchChanged");
    case "default_branch_unknown":
      return t("git.action.error.defaultBranchUnknown");
    case "push_destination_differs":
      return t("git.action.pushDestinationBody", { ref: result.remoteRef ?? "" });
    case "default_branch_confirmation":
      return t("git.action.error.defaultBranchConfirmation");
    case "invalid_commit_message":
      return t("git.action.error.message");
    case "invalid_file_selection":
      return t("git.action.error.selection");
    case "generation_failed":
    case "generation_unavailable":
      return t("git.action.error.generation");
    case "unresolved_conflicts":
      return t("git.action.error.unresolvedConflicts");
    case "merge_requires_full_index":
      return t("git.action.mergeFullIndex");
    case "index_unavailable":
      return t("git.action.error.indexUnavailable");
    case "index_sync_failed":
      return t("git.action.error.indexSyncFailed", { commit: result.commitSha ?? "", branch: result.branch ?? "" });
    case "commit_result_unknown":
      return t("git.action.error.commitResultUnknown", { branch: result.branch ?? "" });
    case "feature_branch_retained":
      return t("git.action.error.featureBranchRetained", { branch: result.branch ?? "" });
    case "feature_branch_rollback_failed":
      return t("git.action.error.featureBranchRollbackFailed", { branch: result.branch ?? "" });
    case "operation_in_progress":
      return t("git.action.error.operation");
    default:
      return failureText(result.code);
  }
}

function disabledHint(action: GitQuickAction): string | undefined {
  switch (action) {
    case "busy":
      return t("git.action.busy");
    case "unavailable":
      return t("git.action.unavailable");
    case "detached":
      return t("git.action.detached");
    case "diverged":
      return t("git.action.diverged");
    case "noRemote":
      return t("git.action.noRemote");
    case "noCommitsToPush":
      return t("git.action.noCommitsToPush");
    case "upToDate":
      return t("git.action.upToDate");
    default:
      return undefined;
  }
}

function quickIcon(action: GitQuickAction): IconName {
  switch (action) {
    case "pull":
      return "pull";
    case "push":
    case "noCommitsToPush":
    case "noRemote":
      return "push";
    default:
      return "commit";
  }
}

function pushHint(action: GitQuickAction): string {
  switch (action) {
    case "detached":
      return t("git.menu.detached");
    case "noRemote":
      return t("git.action.noRemote");
    case "pull":
    case "diverged":
      return t("git.menu.behind");
    case "busy":
      return t("git.action.busy");
    case "unavailable":
      return t("git.action.unavailable");
    default:
      return t("git.action.noCommitsToPush");
  }
}

export function GitActions(props: { thread: ThreadView }) {
  const info = signal<GitActionInfoView | null>(null);
  const target = signal<{ thread: ThreadView; info: GitActionInfoView; push: boolean } | null>(null);
  const dialogInfo = () => target()?.info;
  const busy = signal(false);
  const files = signal<GitDiffFileView[]>([]);
  const selected = signal<string[]>([]);
  const message = signal("");
  const result = signal<GitActionView | null>(null);
  const confirmation = signal(false);
  const retryBranch = signal<string | null>(null);
  const lastPush = signal<{ threadId: string; output: GitActionView } | null>(null);
  const pushOutputOpen = signal(false);
  const output = () => lastPush()?.threadId === props.thread.threadId ? lastPush()?.output : undefined;
  const dialogLabel = () => target()?.push ? t("git.action.commitPush") : t("git.action.commit");

  let request = 0;
  const refresh = (thread: ThreadView) => {
    const id = ++request;
    void gitActionInfo(thread).then((loaded) => {
      if (request === id) info.set(loaded ?? null);
    });
  };
  effect(() => refresh(props.thread));

  const choice = () => info()?.action ?? "unavailable";
  const canCommit = () => choice() === "commit" || choice() === "commitPush";
  const primaryLabel = () => {
    switch (choice()) {
      case "diverged": return t("git.action.syncRef");
      case "pull": return t("git.action.pull");
      case "noCommitsToPush":
      case "push": return t("git.action.push");
      case "commitPush": return t("git.action.commitPush");
      default: return t("git.action.commit");
    }
  };
  const allSelected = () => files().length > 0 && selected().length === files().length;
  const canSubmit = () => !dialogInfo()?.unresolvedConflicts
    && result()?.reason !== "index_sync_failed" && result()?.reason !== "commit_result_unknown"
    && (selected().length > 0 || dialogInfo()?.merging === true)
    && !busy() && (message().trim().length > 0 || dialogInfo()?.canGenerate === true);

  const loadFiles = async (push: boolean) => {
    const thread = props.thread;
    const options = info();
    if (!options) return;
    const diff = options.merging ? null : await gitDiff(
      thread.threadId, { scope: "uncommitted", ignoreWhitespace: false }, thread.envId,
    );
    if (diff?.error) {
      showToast(() => failureText(diff.error));
      return;
    }
    if (props.thread.threadId !== thread.threadId) return;
    files.set(diff?.files ?? []);
    selected.set(diff?.files.map((file) => file.path) ?? []);
    result.set(null);
    message.set("");
    confirmation.set(false);
    retryBranch.set(null);
    target.set({ thread, info: options, push });
  };

  const generate = async () => {
    const dialog = target();
    if (!dialog) return undefined;
    const generated = await gitCommitMessage(dialog.thread, selected());
    if (!generated.ok || !generated.message) {
      result.set(generated);
      return undefined;
    }
    message.set(generated.message);
    return generated.message;
  };

  const withBusy = async (action: () => Promise<void>) => {
    if (busy()) return;
    busy.set(true);
    result.set(null);
    try {
      await action();
    } finally {
      busy.set(false);
    }
  };

  const refreshAfterMutation = (thread: ThreadView) => {
    if (props.thread.threadId === thread.threadId) refresh(thread);
    refreshGit(thread);
  };

  const push = async (thread: ThreadView, branch: string | null | undefined, confirmed: boolean, destination?: string) => {
    const outcome = await gitPush(thread, branch, confirmed, destination);
    lastPush.set({ threadId: thread.threadId, output: outcome });
    refreshAfterMutation(thread);
    return outcome;
  };

  const confirmPush = (thread: ThreadView, branch: string) => askConfirm({
    title: t("git.action.confirmPush"),
    target: { icon: "folder", name: shortPath(rootOf(thread) ?? "") },
    body: t("git.action.confirmPushBody", { branch }),
    action: t("git.action.pushTo", { branch }),
  });

  const confirmDestination = (branch: string | null | undefined, ref: string) => askConfirm({
    title: t("git.action.pushDestinationTitle"),
    target: { icon: "branch", name: branch ? `${branch} → ${shortRef(ref)}` : shortRef(ref) },
    body: t("git.action.pushDestinationBody", { ref: shortRef(ref) }),
    action: t("git.action.pushDestinationAction"),
  });

  const pushWithConfirmation = async (thread: ThreadView, branch: string | null | undefined, confirmed: boolean) => {
    const outcome = await push(thread, branch, confirmed);
    if (outcome.reason === "push_destination_differs" && outcome.remoteRef) {
      if (!await confirmDestination(branch, outcome.remoteRef)) return outcome;
      return push(thread, branch, confirmed, outcome.remoteRef);
    }
    return outcome;
  };

  const pushOnly = async () => {
    const current = info();
    const thread = props.thread;
    if (!current) return;
    if (current.isDefaultBranch && !await confirmPush(thread, current.branch ?? "")) return;
    let outcome = await pushWithConfirmation(thread, current.branch, current.isDefaultBranch);
    if (!current.isDefaultBranch && outcome.reason === "default_branch_confirmation" && outcome.branch) {
      if (!await confirmPush(thread, outcome.branch)) return;
      outcome = await pushWithConfirmation(thread, current.branch, true);
    }
    if (!outcome.ok) showToast(() => errorText(outcome));
  };

  const commit = (featureBranch: boolean) => withBusy(async () => {
    const dialog = target();
    if (!dialog) return;
    const { thread, info: prepared } = dialog;
    if (prepared.isDefaultBranch && !featureBranch && !confirmation()) {
      confirmation.set(true);
      return;
    }
    const subject = message().trim() || await generate();
    if (!subject) return;
    const outcome = await gitCommit(thread, {
      message: subject,
      filePaths: selected(),
      expectedBranch: prepared.branch,
      confirmDefault: confirmation(),
      featureBranch,
    });
    refreshAfterMutation(thread);
    if (!outcome.ok) {
      result.set(outcome);
      return;
    }
    if (dialog.push && outcome.branch) {
      const pushed = await pushWithConfirmation(thread, outcome.branch, confirmation());
      if (!pushed.ok) {
        retryBranch.set(outcome.branch);
        result.set(pushed);
        return;
      }
    }
    target.set(null);
  });

  const retry = () => withBusy(async () => {
    const dialog = target();
    const branch = retryBranch();
    if (!dialog || !branch) return;
    const failedPush = output();
    const destination = failedPush?.reason === "default_branch_confirmation" ? failedPush.branch : null;
    if (destination && !await confirmPush(dialog.thread, destination)) return;
    const outcome = await pushWithConfirmation(dialog.thread, branch, confirmation() || destination != null);
    if (outcome.ok) target.set(null);
    else result.set(outcome);
  });

  const primary = () => withBusy(async () => {
    if (canCommit()) return loadFiles(choice() === "commitPush");
    if (choice() === "push") return pushOnly();
    if (choice() === "pull") {
      const thread = props.thread;
      const outcome = await gitPull(thread);
      refreshAfterMutation(thread);
      if (!outcome.ok) showToast(() => errorText(outcome));
    }
  });

  const toggle = (path: string, checked: boolean) => {
    selected.update((current) => checked ? [...current, path] : current.filter((file) => file !== path));
  };

  return (
    <If when={info()?.repo}>
      <View class="w-full" testID="details-git-actions">
        <SplitRow
          icon={quickIcon(choice())}
          label={primaryLabel()}
          accessibilityLabel={disabledHint(choice()) ?? primaryLabel()}
          tooltip={disabledHint(choice())}
          disabled={busy() || (!canCommit() && choice() !== "pull" && choice() !== "push")}
          testID="git-action-primary"
          menuLabel={t("git.action.label")}
          triggerTestID="git-action-menu"
          menuIcon={busy() ? "loader" : "chevron-down"}
          onPress={() => void primary()}
        >
          <MenuItem icon="commit" label={t("git.action.commit")} disabled={busy() || !info()?.canCommit}
            hint={info()?.canCommit ? undefined : t("git.menu.cleanTree")}
            onSelect={() => void withBusy(() => loadFiles(false))} />
          <MenuItem testID="git-action-push-only" icon="push" label={t("git.action.push")} disabled={busy() || !info()?.canPush}
            hint={info()?.canPush ? undefined : pushHint(choice())}
            onSelect={() => void withBusy(pushOnly)} />
          <MenuItem testID="git-action-create-pr" icon="pull-request" label={t("git.action.createPr")} disabled
            hint={t("git.menu.prUnavailable")} />
          <If when={output()}>
            <MenuSeparator />
            <MenuItem testID="git-push-output" label={t("git.action.output")} onSelect={() => pushOutputOpen.set(true)} />
          </If>
        </SplitRow>
      </View>
      <Dialog open={target() !== null} title={retryBranch() ? t("git.action.push") : confirmation()
        ? (target()?.push ? t("git.action.confirmCommitPush") : t("git.action.confirmDefault")) : dialogLabel()}
        closeLabel={t("common.close")} testID="git-commit-dialog" onOpen={() => {}}
        onOpenChange={(next) => { if (!next && !busy()) target.set(null); }}
        actions={
          <>
            <Button label={t("common.cancel")} disabled={busy()} onPress={() => target.set(null)} />
            <If when={!retryBranch() && dialogInfo()?.isDefaultBranch && !dialogInfo()?.merging}>
              <Button testID="git-commit-on-branch" label={t("git.action.onNewBranch")} disabled={!canSubmit()}
                onPress={() => void commit(true)} />
            </If>
            <Button variant="solid" testID="git-commit-confirm"
              label={retryBranch() ? t("git.action.retryPush") : confirmation()
                ? (target()?.push ? t("git.action.commitPushTo", { branch: dialogInfo()?.branch ?? "" })
                  : t("git.action.commitTo", { branch: dialogInfo()?.branch ?? "" }))
                : dialogLabel()}
              disabled={retryBranch() ? busy() : !canSubmit()} busy={busy()}
              onPress={() => void (retryBranch() ? retry() : commit(false))} />
          </>
        }
      >
        <If when={rootOf(target()?.thread ?? props.thread)}>{(root) => <Txt size="small" tone="3">{t("git.action.folder", { path: shortPath(root()) })}</Txt>}</If>
        <Txt size="small" tone="3">{t("git.action.branch", { branch: retryBranch() ?? dialogInfo()?.branch ?? "" })}</Txt>
        <If when={confirmation() && !retryBranch()}>
          <Txt>{target()?.push ? t("git.action.confirmCommitPushBody", { branch: dialogInfo()?.branch ?? "" })
            : t("git.action.confirmBody", { branch: dialogInfo()?.branch ?? "" })}</Txt>
        </If>
        <If when={retryBranch()}>
          <Txt>{t("git.action.commitSucceeded")}</Txt>
        </If>
        <If when={dialogInfo()?.unresolvedConflicts}>
          <Txt tone="warning">{t("git.action.error.unresolvedConflicts")}</Txt>
        </If>
        <If when={dialogInfo()?.merging && !dialogInfo()?.unresolvedConflicts}>
          <Txt>{t("git.action.mergeFullIndex")}</Txt>
        </If>
        <If when={!retryBranch() && files().length > 0 && !dialogInfo()?.unresolvedConflicts}>
          <View class="flex-row items-center justify-between gap-2">
            <Txt grow>{t("git.action.includeAll")}</Txt>
            <Txt tone="3">{t("git.action.selected", { selected: selected().length, total: files().length })}</Txt>
            <Checkbox label={t("git.action.includeAll")} checked={allSelected()} indeterminate={selected().length > 0 && !allSelected()} disabled={busy()}
              onChange={(checked) => selected.set(checked ? files().map((file) => file.path) : [])} />
          </View>
          <Each of={files()} key={(file) => file.path}>
            {(file) => (
              <View class="min-w-0 flex-row items-center justify-between gap-2">
                <Txt size="small" lines={1} grow>{file().path}</Txt>
                <Checkbox label={t("git.action.includeFile", { path: file().path })}
                  checked={selected().includes(file().path)} disabled={busy()}
                  testID={`git-include-${file().path}`} onChange={(checked) => toggle(file().path, checked)} />
              </View>
            )}
          </Each>
        </If>
        <If when={!retryBranch()}><View class="gap-1">
          <Txt>{dialogInfo()?.canGenerate ? t("git.action.messageOptional") : t("git.action.message")}</Txt>
          <Input testID="git-commit-message" value={message()} disabled={busy()} variant="box"
            accessibilityLabel={t("git.action.message")}
            placeholder={dialogInfo()?.canGenerate ? t("git.action.messagePlaceholder") : t("git.action.message")}
            onChange={(value) => message.set(value)} />
          <If when={dialogInfo()?.canGenerate}>
            <Button label={t("git.action.generate")} testID="git-commit-generate" disabled={busy() || dialogInfo()?.unresolvedConflicts || (!selected().length && !dialogInfo()?.merging)}
              onPress={() => void withBusy(async () => { await generate(); })} />
          </If>
        </View></If>
        <If when={result()}>
          {(failure) => (
            <View class="gap-1">
              <Txt tone="warning">{errorText(failure())}</Txt>
              <If when={failure().stdout}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
              <If when={failure().stderr}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
            </View>
          )}
        </If>
      </Dialog>
      <Dialog open={pushOutputOpen() && output() != null} title={t("git.action.output")} closeLabel={t("common.close")}
        testID="git-push-output-dialog" onOpen={() => {}} onOpenChange={(next) => pushOutputOpen.set(next)}
        actions={<Button label={t("common.close")} onPress={() => pushOutputOpen.set(false)} />}>
        <If when={output()?.upstreamBranch}>
          {(branch) => <Txt>{t("git.action.upstream", { branch: branch() })}</Txt>}
        </If>
        <If when={output()?.stdout}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
        <If when={output()?.stderr}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
      </Dialog>
    </If>
  );
}
