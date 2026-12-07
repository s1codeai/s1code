import { Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { GitActionProgressLabel, GitActionProgressView, GitActionView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { MiddleTxt, Txt } from "../../ui/Txt";
import { shortPath } from "../../shared/names";
import { DiffCounts } from "../thread/FileList";
import { errorText, type GitActionsState } from "./gitFlow";

export function CommandOutput(props: { result: GitActionView }) {
  return (
    <>
      <If when={props.result.stdout}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
      <If when={props.result.stderr}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
    </>
  );
}

export const phaseLabels: Record<GitActionProgressLabel, () => string> = {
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

function dialogTitle(git: GitActionsState): string {
  if (git.retryBranch()) return git.target()?.action === "commitPushPr" ? t("git.action.createPr") : t("git.action.push");
  return t("git.action.commit");
}

function confirmLabel(git: GitActionsState): string {
  if (git.retryBranch()) return git.target()?.action === "commitPushPr" ? t("git.action.retryPr") : t("git.action.retryPush");
  return t("git.action.commit");
}

export function CommitDialog(props: { git: GitActionsState }) {
  const git = props.git;
  const editing = signal(false);
  const isSelected = (path: string) => git.selected().includes(path);
  const totals = () => git.files().filter((file) => isSelected(file.path)).reduce(
    (sum, file) => ({ additions: sum.additions + file.additions, deletions: sum.deletions + file.deletions }),
    { additions: 0, deletions: 0 },
  );
  const hookFailureShown = (failure: GitActionView) => failure.code === "gitCommitHookFailed"
    && git.progress().some((action) => action.hooks.some((hook) =>
      hook.name === failure.hookName && hook.exitCode != null && hook.exitCode !== 0));
  return (
    <Dialog open={git.target() !== null} title={dialogTitle(git)}
      closeLabel={t("common.close")} testID="git-commit-dialog" onOpen={() => editing.set(false)}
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
      <View class="gap-1 rounded-lg border border-line-1 bg-surface-1 px-2.5 py-2">
        <If when={git.target()?.cwd}>{(root) => <MiddleTxt size="small" tone="3" value={t("git.action.folder", { path: shortPath(root()) })} />}</If>
        <View class="min-w-0 flex-row items-center gap-2">
          <MiddleTxt size="small" weight="medium" grow value={t("git.action.branch", { branch: git.retryBranch() ?? git.dialogInfo()?.branch ?? "" })} />
          <If when={git.dialogInfo()?.isDefaultBranch && !git.retryBranch()}>
            <View class="shrink-0 rounded-sm bg-warning/10 px-1.5">
              <Txt size="kbd" tone="warning">{t("git.action.defaultBranch")}</Txt>
            </View>
          </If>
        </View>
      </View>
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
      <If when={!git.retryBranch()}>
        <View class="gap-1.5">
          <View class="flex-row items-center gap-2">
            <If when={editing()}>
              <Checkbox label={t("git.action.includeAll")} checked={git.allSelected()} indeterminate={git.selected().length > 0 && !git.allSelected()} disabled={git.busy()}
                onChange={(checked) => git.selected.set(checked ? git.files().map((file) => file.path) : [])} />
            </If>
            <Txt size="small" tone="3" weight="medium" grow>{t("git.action.files")} {t("git.action.selected", {
              selected: git.selected().length, total: git.files().length,
            })}</Txt>
            <If when={git.files().length > 0 && !git.dialogInfo()?.merging && !git.dialogInfo()?.unresolvedConflicts}>
              <Button testID="git-commit-edit-files" label={editing() ? t("git.action.doneEditing") : t("git.action.editFiles")}
                disabled={git.busy()} onPress={() => editing.set(!editing())} />
            </If>
          </View>
          <If when={!git.dialogInfo()?.merging && !git.dialogInfo()?.unresolvedConflicts}>
            <Txt size="small" tone="3">{t("git.action.fileScope")}</Txt>
          </If>
          <If when={git.files().length > 0}>
            <Scroll class="max-h-[176px] rounded-md border border-line-1 bg-surface-1" contentClass="p-1">
              <Each of={git.files()} key={(file) => file.path}>
                {(file) => (
                  <View class="min-h-7 min-w-0 flex-row items-center gap-2 rounded-md px-1.5 hover:bg-surface-2">
                    <If when={editing()}>
                      <Checkbox label={t("git.action.includeFile", { path: file().path })}
                        checked={isSelected(file().path)} disabled={git.busy()}
                        testID={`git-include-${file().path}`} onChange={(checked) => git.toggle(file().path, checked)} />
                    </If>
                    <MiddleTxt size="code" grow tone={isSelected(file().path) ? "2" : "4"} value={file().path} />
                    <If when={file().status === "conflicted"} else={
                      <If when={isSelected(file().path)} else={<Txt size="small" tone="4">{t("git.action.excludedFile")}</Txt>}>
                        <DiffCounts added={file().additions} removed={file().deletions} showZero />
                      </If>
                    }>
                      <Txt size="small" tone="warning">{t("git.action.conflictedFile")}</Txt>
                    </If>
                  </View>
                )}
              </Each>
            </Scroll>
            <View class="flex-row justify-end"><DiffCounts added={totals().additions} removed={totals().deletions} showZero /></View>
          </If>
        </View>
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
