import { View } from "nsh";
import { t } from "nsh/i18n";
import { rootOf } from "../../store/session";
import type { GitActionProgressLabel, GitActionProgressView, GitActionView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { Txt } from "../../ui/Txt";
import { shortPath } from "../../shared/names";
import { errorText, type GitActionsState } from "./gitFlow";

export function CommandOutput(props: { result: GitActionView }) {
  return (
    <>
      <If when={props.result.stdout}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
      <If when={props.result.stderr}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
    </>
  );
}

const phaseLabels: Record<GitActionProgressLabel, () => string> = {
  preparingFeatureBranch: () => t("git.progress.preparingBranch"),
  generatingCommitMessage: () => t("git.progress.generatingCommit"),
  committing: () => t("git.progress.committing"),
  pushing: () => t("git.progress.pushing"),
  generatingPrContent: () => t("git.progress.generatingPr"),
  creatingPr: () => t("git.progress.creatingPr"),
};

export function GitProgress(props: { actions: GitActionProgressView[] }) {
  return (
    <If when={props.actions.length > 0}>
      <View class="gap-2" testID="git-action-progress">
        <Each of={props.actions} key={(action) => action.actionId}>
          {(action) => (
            <View class="min-w-0 gap-1">
              <If when={action().running ? action().label : null}>
                {(label) => <Txt size="small" tone="2">{phaseLabels[label()]()}</Txt>}
              </If>
              <Each of={action().hooks}>
                {(hook) => {
                  const status = () => {
                    const { name, running, exitCode } = hook();
                    if (running) return t("git.progress.runningHook", { name });
                    if (exitCode == null) return t("git.progress.finishedHook", { name });
                    return t("git.progress.hookExitCode", { name, code: exitCode });
                  };
                  return <Txt size="small" tone={(hook().exitCode ?? 0) === 0 ? "3" : "warning"}>{status()}</Txt>;
                }}
              </Each>
              <If when={action().lines.length > 0}>
                <Txt size="code" tone="3" testID="git-hook-output">{action().lines.join("\n")}</Txt>
              </If>
            </View>
          )}
        </Each>
      </View>
    </If>
  );
}

function commitLabel(git: GitActionsState): string {
  if (git.target()?.action === "commitPushPr") return t("git.action.commitPushPr");
  return git.target()?.action === "commitPush" ? t("git.action.commitPush") : t("git.action.commit");
}

function confirmTitle(git: GitActionsState): string {
  return git.target()?.action === "commitPush" ? t("git.action.confirmCommitPush") : t("git.action.confirmDefault");
}

function dialogTitle(git: GitActionsState): string {
  if (git.retryBranch()) return git.target()?.action === "commitPushPr" ? t("git.action.createPr") : t("git.action.push");
  return git.confirmation() ? confirmTitle(git) : commitLabel(git);
}

function confirmLabel(git: GitActionsState): string {
  if (git.retryBranch()) return git.target()?.action === "commitPushPr" ? t("git.action.retryPr") : t("git.action.retryPush");
  if (!git.confirmation()) return commitLabel(git);
  const branch = git.dialogInfo()?.branch ?? "";
  return git.target()?.action === "commitPush" ? t("git.action.commitPushTo", { branch }) : t("git.action.commitTo", { branch });
}

function confirmBody(git: GitActionsState): string {
  const branch = git.dialogInfo()?.branch ?? "";
  return git.target()?.action === "commitPush" ? t("git.action.confirmCommitPushBody", { branch }) : t("git.action.confirmBody", { branch });
}

export function CommitDialog(props: { git: GitActionsState; thread: ThreadView }) {
  const git = props.git;
  const hookFailureShown = (failure: GitActionView) => failure.code === "gitCommitHookFailed"
    && git.progress().some((action) => action.hooks.some((hook) =>
      hook.name === failure.hookName && hook.exitCode != null && hook.exitCode !== 0));
  return (
    <Dialog open={git.target() !== null} title={dialogTitle(git)}
      closeLabel={t("common.close")} testID="git-commit-dialog" onOpen={() => {}}
      onOpenChange={(next) => { if (!next && !git.busy()) git.target.set(null); }}
      actions={
        <>
          <Button label={t("common.cancel")} disabled={git.busy()} onPress={() => git.target.set(null)} />
          <If when={!git.retryBranch() && git.dialogInfo()?.isDefaultBranch && !git.dialogInfo()?.merging}>
            <Button testID="git-commit-on-branch" label={t("git.action.onNewBranch")} disabled={!git.canSubmit()}
              onPress={() => void git.commit(true)} />
          </If>
          <Button variant="solid" testID="git-commit-confirm"
            label={confirmLabel(git)}
            disabled={git.retryBranch() ? git.busy() : !git.canSubmit()} busy={git.busy()}
            onPress={() => void (git.retryBranch() ? git.retry() : git.commit(false))} />
        </>
      }
    >
      <If when={rootOf(git.target()?.thread ?? props.thread)}>{(root) => <Txt size="small" tone="3">{t("git.action.folder", { path: shortPath(root()) })}</Txt>}</If>
      <Txt size="small" tone="3">{t("git.action.branch", { branch: git.retryBranch() ?? git.dialogInfo()?.branch ?? "" })}</Txt>
      <If when={git.confirmation() && !git.retryBranch()}>
        <Txt>{confirmBody(git)}</Txt>
      </If>
      <If when={git.retryBranch()}>
        <Txt>{git.target()?.action === "commitPushPr" ? t("git.action.commitSucceededPr") : t("git.action.commitSucceeded")}</Txt>
      </If>
      <GitProgress actions={git.progress()} />
      <If when={git.dialogInfo()?.unresolvedConflicts}>
        <Txt tone="warning">{t("git.action.error.unresolvedConflicts")}</Txt>
      </If>
      <If when={git.dialogInfo()?.merging && !git.dialogInfo()?.unresolvedConflicts}>
        <Txt>{t("git.action.mergeFullIndex")}</Txt>
      </If>
      <If when={!git.retryBranch() && git.files().length > 0 && !git.dialogInfo()?.unresolvedConflicts}>
        <View class="flex-row items-center justify-between gap-2">
          <Txt grow>{t("git.action.includeAll")}</Txt>
          <Txt tone="3">{t("git.action.selected", { selected: git.selected().length, total: git.files().length })}</Txt>
          <Checkbox label={t("git.action.includeAll")} checked={git.allSelected()} indeterminate={git.selected().length > 0 && !git.allSelected()} disabled={git.busy()}
            onChange={(checked) => git.selected.set(checked ? git.files().map((file) => file.path) : [])} />
        </View>
        <Each of={git.files()} key={(file) => file.path}>
          {(file) => (
            <View class="min-w-0 flex-row items-center justify-between gap-2">
              <Txt size="small" lines={1} grow>{file().path}</Txt>
              <Checkbox label={t("git.action.includeFile", { path: file().path })}
                checked={git.selected().includes(file().path)} disabled={git.busy()}
                testID={`git-include-${file().path}`} onChange={(checked) => git.toggle(file().path, checked)} />
            </View>
          )}
        </Each>
      </If>
      <If when={!git.retryBranch()}>
        <View class="gap-1">
          <Txt>{git.dialogInfo()?.canGenerate ? t("git.action.messageOptional") : t("git.action.message")}</Txt>
          <Input testID="git-commit-message" value={git.message()} disabled={git.busy()} variant="box"
            accessibilityLabel={t("git.action.message")}
            placeholder={git.dialogInfo()?.canGenerate ? t("git.action.messagePlaceholder") : t("git.action.message")}
            onChange={(value) => git.message.set(value)} />
          <If when={git.dialogInfo()?.canGenerate}>
            <Button label={t("git.action.generate")} testID="git-commit-generate" disabled={git.busy() || git.dialogInfo()?.unresolvedConflicts || (!git.selected().length && !git.dialogInfo()?.merging)}
              onPress={() => void git.generate()} />
          </If>
        </View>
      </If>
      <If when={git.result()}>
        {(failure) => (
          <View class="gap-1">
            <If when={!hookFailureShown(failure())}>
              <Txt tone="warning">{errorText(failure())}</Txt>
            </If>
            <If when={!git.progress().some((action) => action.lines.length > 0)}>
              <CommandOutput result={failure()} />
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}
