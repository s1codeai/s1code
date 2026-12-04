import { effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { rootOf, type ThreadView } from "../../store/client";
import {
  gitActionInfo, gitCommit, gitCommitMessage, gitDiff, gitPull,
  type GitActionInfoView, type GitActionView, type GitDiffFileView, type GitQuickAction,
} from "../../store/workbench";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { Input } from "../../ui/Input";
import { Checkbox } from "../../ui/Checkbox";
import { Txt } from "../../ui/Txt";
import { failureText } from "../shell/failures";
import { showToast } from "../../ui/Toast";
import { refreshGit } from "./git";
import { shortPath } from "../shell/names";

function errorText(result: GitActionView): string {
  switch (result.reason) {
    case "index_locked":
      return t("git.action.error.indexLocked");
    case "nothing_to_commit":
      return t("git.action.error.noChanges");
    case "branch_changed":
      return t("git.action.error.branchChanged");
    case "invalid_commit_message":
      return t("git.action.error.message");
    case "invalid_file_selection":
      return t("git.action.error.selection");
    case "generation_failed":
    case "generation_unavailable":
      return t("git.action.error.generation");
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
    case "upToDate":
      return t("git.action.upToDate");
    default:
      return undefined;
  }
}

export function GitActions(props: { thread: ThreadView }) {
  const info = signal<GitActionInfoView | null>(null);
  const target = signal<{ thread: ThreadView; info: GitActionInfoView } | null>(null);
  const dialogInfo = () => target()?.info;
  const busy = signal(false);
  const files = signal<GitDiffFileView[]>([]);
  const selected = signal<string[]>([]);
  const message = signal("");
  const result = signal<GitActionView | null>(null);
  const confirmation = signal(false);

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
  const primaryLabel = () => choice() === "pull" ? t("git.action.pull") : t("git.action.commit");
  const allSelected = () => files().length > 0 && selected().length === files().length;
  const canSubmit = () => (selected().length > 0 || dialogInfo()?.merging === true)
    && !busy() && (message().trim().length > 0 || dialogInfo()?.canGenerate === true);

  const loadFiles = async () => {
    const thread = props.thread;
    const options = info();
    if (!options) return;
    const diff = await gitDiff(thread.threadId, { scope: "uncommitted", ignoreWhitespace: false }, thread.envId);
    if (diff.error) {
      showToast(() => failureText(diff.error));
      return;
    }
    if (props.thread.threadId !== thread.threadId) return;
    files.set(diff.files);
    selected.set(diff.files.map((file) => file.path));
    result.set(null);
    message.set("");
    confirmation.set(false);
    target.set({ thread, info: options });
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
    if (outcome.ok) target.set(null);
    else result.set(outcome);
  });

  const primary = () => withBusy(async () => {
    if (canCommit()) return loadFiles();
    if (choice() === "pull") {
      const outcome = await gitPull(props.thread);
      refreshAfterMutation(props.thread);
      if (!outcome.ok) showToast(() => errorText(outcome));
    }
  });

  const toggle = (path: string, checked: boolean) => {
    selected.update((current) => checked ? [...current, path] : current.filter((file) => file !== path));
  };

  return (
    <If when={info()?.repo}>
      <View class="min-h-8 w-full flex-row items-center gap-2.5 px-2.5" testID="details-git-actions">
        <Icon name="branch" size={14} tone="3" />
        <Txt tone="2" grow>{t("git.action.label")}</Txt>
        <Button variant="outline" testID="git-action-primary" label={primaryLabel()}
          accessibilityLabel={disabledHint(choice()) ?? primaryLabel()}
          disabled={busy() || (!canCommit() && choice() !== "pull")} onPress={() => void primary()} />
      </View>
      <Dialog open={target() !== null} title={confirmation() ? t("git.action.confirmDefault") : t("git.action.commit")}
        closeLabel={t("common.close")} testID="git-commit-dialog" onOpen={() => {}}
        onOpenChange={(next) => { if (!next && !busy()) target.set(null); }}
        actions={
          <>
            <Button label={t("common.cancel")} disabled={busy()} onPress={() => target.set(null)} />
            <If when={dialogInfo()?.isDefaultBranch && !dialogInfo()?.merging}>
              <Button testID="git-commit-on-branch" label={t("git.action.onNewBranch")} disabled={!canSubmit()}
                onPress={() => void commit(true)} />
            </If>
            <Button variant="solid" testID="git-commit-confirm"
              label={confirmation() ? t("git.action.commitTo", { branch: dialogInfo()?.branch ?? "" }) : t("git.action.commit")}
              disabled={!canSubmit()} busy={busy()} onPress={() => void commit(false)} />
          </>
        }
      >
        <If when={rootOf(target()?.thread ?? props.thread)}>{(root) => <Txt size="small" tone="3">{t("git.action.folder", { path: shortPath(root()) })}</Txt>}</If>
        <Txt size="small" tone="3">{t("git.action.branch", { branch: dialogInfo()?.branch ?? "" })}</Txt>
        <If when={confirmation()}>
          <Txt>{t("git.action.confirmBody", { branch: dialogInfo()?.branch ?? "" })}</Txt>
        </If>
        <If when={files().length > 0}>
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
        <View class="gap-1">
          <Txt>{dialogInfo()?.canGenerate ? t("git.action.messageOptional") : t("git.action.message")}</Txt>
          <Input testID="git-commit-message" value={message()} disabled={busy()} variant="box"
            accessibilityLabel={t("git.action.message")}
            placeholder={dialogInfo()?.canGenerate ? t("git.action.messagePlaceholder") : t("git.action.message")}
            onChange={(value) => message.set(value)} />
          <If when={dialogInfo()?.canGenerate}>
            <Button label={t("git.action.generate")} testID="git-commit-generate" disabled={busy() || (!selected().length && !dialogInfo()?.merging)}
              onPress={() => void withBusy(async () => { await generate(); })} />
          </If>
        </View>
        <If when={result()}>
          {(failure) => (
            <View class="gap-1">
              <Txt tone="warning">{errorText(failure())}</Txt>
              <If when={failure().stderr}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
            </View>
          )}
        </If>
      </Dialog>
    </If>
  );
}
