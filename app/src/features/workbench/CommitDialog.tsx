import { computed, Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import type { GitActionProgressLabel, GitActionProgressView, GitActionView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog, DialogNotice } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { SkeletonBar, SkeletonRows } from "../../ui/Skeleton";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import { VirtualRows } from "../../ui/VirtualRows";
import { fileTotals } from "./diff";
import { DiffCounts } from "../../shared/DiffCounts";
import { errorText, type GitActionsState } from "./gitFlow";
import { scrollbarTheme } from "../../ui/scrollbar";
import { fieldFocus, cardInset, rowShell, textFrame } from "../../ui/styles";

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
  return t("git.action.commitTitle");
}

function confirmLabel(git: GitActionsState): string {
  if (git.retryBranch()) return git.target()?.action === "commitPushPr" ? t("git.action.retryPr") : t("git.action.retryPush");
  return t("git.action.commit");
}

const SHOWN_FILES = 7;

export function CommitDialog(props: { git: GitActionsState }) {
  const git = props.git;
  const selected = computed(() => new Set(git.selected()));
  const isSelected = (path: string) => selected().has(path);
  const totals = computed(() => fileTotals(git.files(), selected()));
  const hookFailureShown = (failure: GitActionView) => failure.code === "gitCommitHookFailed"
    && git.progress().some((action) => action.hooks.some((hook) =>
      hook.name === failure.hookName && hook.exitCode != null && hook.exitCode !== 0));
  const fileEditable = () => !git.dialogInfo()?.merging && !git.dialogInfo()?.unresolvedConflicts;
  const canBranch = () => !git.retryBranch() && Boolean(git.dialogInfo()?.isDefaultBranch) && !git.dialogInfo()?.merging;
  const primary = () => {
    if (git.retryBranch()) {
      if (!git.busy()) void git.retry();
    } else if (git.canSubmit()) void git.commit(false);
  };
  const onBranch = () => {
    if (canBranch() && git.canSubmit()) void git.commit(true);
  };
  return (
    <Dialog open={git.target() !== null} title={dialogTitle(git)} busy={git.busy()} sticky={git.message().trim() !== ""}
      dismissLabel={t("common.cancel")} testID="git-commit-dialog"
      onOpenChange={(next) => { if (!next) git.target.set(null); }}
      onSubmit={primary} onAlternate={onBranch}
      meta={
        <View class="min-w-0 shrink flex-row items-center gap-1.5" testID="git-commit-branch">
          <Icon name="branch" size={14} tone="3" />
          <Txt tone="2" shrink lines={1} middle>{git.retryBranch() ?? git.dialogInfo()?.branch ?? ""}</Txt>
          <If when={git.dialogInfo()?.isDefaultBranch && !git.retryBranch()}>
            <Txt size="small" tone="warning">{t("git.action.defaultBranch")}</Txt>
          </If>
        </View>
      }
      actions={
        <>
          <If when={canBranch()}>
            <Button variant="outline" testID="git-commit-on-branch" label={t("git.action.onNewBranch")} keys="mod+shift+enter"
              disabled={!git.canSubmit()} onPress={onBranch} />
          </If>
          <Button variant="solid" testID="git-commit-confirm" keys="mod+enter"
            label={confirmLabel(git)} labels={[t("git.action.commit"), t("git.action.retryPr"), t("git.action.retryPush")]}
            disabled={git.retryBranch() ? git.busy() : !git.canSubmit()} busy={git.busy()}
            onPress={primary} />
        </>
      }
    >
      <If when={git.retryBranch()} else={
        <>
          <View class={`min-w-0 border-line-2 ${textFrame} ${fieldFocus}`}>
            <View class="min-w-0 flex-row">
              <TextField testID="git-commit-message" value={git.message()} disabled={git.busy()} multiline width="full" variant="bare" autoFocus
                label={t("git.action.message")}
                placeholder={git.dialogInfo()?.canGenerate ? t("git.action.messagePlaceholder") : t("git.action.message")}
                onEdit={(value) => git.message.set(value)} />
            </View>
            <If when={git.dialogInfo()?.canGenerate}>
              <View class={`flex-row justify-end ${cardInset.body}`}>
                <Button icon="zap" label={t("git.action.generate")} testID="git-commit-generate" busy={git.generating()} disabled={git.busy() || !git.canGenerateMessage()}
                  onPress={() => void git.generate()} />
              </View>
            </If>
          </View>
          <View class="min-w-0 gap-1">
            <View class="min-h-6 flex-row items-center gap-2 px-2">
              <If when={fileEditable() && git.files().length > 1}>
                <Checkbox label={t("git.action.includeAll")} checked={git.allSelected()} indeterminate={git.selected().length > 0 && !git.allSelected()} disabled={git.busy()}
                  testID="git-include-all" onChange={(checked) => git.selected.set(checked ? git.files().map((file) => file.path) : [])} />
              </If>
              <If when={git.readingFiles()} else={
                <If when={!git.fileError()}>
                  <Txt size="small" tone="3">
                    {git.files().length === 0 ? t("git.action.noChanges")
                      : tn("git.action.fileCount", git.files().length, { selected: git.selected().length, total: git.files().length })}
                  </Txt>
                </If>
              }><SkeletonBar class="h-2 w-24" /></If>
              <If when={git.target()?.cwd} else={<View class="flex-1" />}>
                {(root) => <Txt size="small" tone="4" grow testID="git-commit-folder" lines={1} middle>{shortPath(root())}</Txt>}
              </If>
              <If when={git.files().length > 0}>
                <DiffCounts added={totals().added} removed={totals().removed} showZero />
              </If>
            </View>
            <If when={git.fileError()}>
              {(error) => <View class="flex-row items-center gap-2">
                <Txt grow size="small" tone="warning">{error()}</Txt>
                <Button label={t("files.retry")} busy={git.readingFiles()} onPress={() => git.retryFiles()} />
              </View>}
            </If>
            <If when={git.readingFiles() && !git.files().length && !git.fileError()}>
              <View class="overflow-hidden" style={{ height: Math.min(SHOWN_FILES, git.expectedFiles()) * 28 }}>
                <SkeletonRows look="tree" inset={8} count={Math.min(SHOWN_FILES, git.expectedFiles())} testID="git-commit-files-loading" />
              </View>
            </If>
            <If when={git.files().length > 0}>
              <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-49">
                <VirtualRows each={git.files()} keyExtractor={(file) => file.path} estimatedItemSize={28}>
                  {(file) => (
                    <View class={`min-h-7 gap-2 px-2 ${rowShell}`}>
                      <If when={fileEditable()}>
                        <Checkbox label={t("git.action.includeFile", { path: file().path })}
                          checked={isSelected(file().path)} disabled={git.busy()}
                          testID={`git-include-${file().path}`} onChange={(checked) => git.toggle(file().path, checked)} />
                      </If>
                      <Txt size="code" grow tone={isSelected(file().path) ? "1" : "4"} lines={1} middle>{file().path}</Txt>
                      <If when={file().status === "conflicted"} else={
                        <If when={isSelected(file().path)}>
                          <DiffCounts added={file().additions} removed={file().deletions} showZero />
                        </If>
                      }>
                        <Txt size="small" tone="warning">{t("git.action.conflictedFile")}</Txt>
                      </If>
                    </View>
                  )}
                </VirtualRows>
              </Scroll>
            </If>
          </View>
        </>
      }>
        <Txt tone="2">{git.target()?.action === "commitPushPr" ? t("git.action.commitSucceededPr") : t("git.action.commitSucceeded")}</Txt>
      </If>
      <GitProgress actions={git.progress()} />
      <If when={git.dialogInfo()?.unresolvedConflicts}>
        <DialogNotice tone="error" title={t("git.action.error.unresolvedConflicts")} />
      </If>
      <If when={git.dialogInfo()?.merging && !git.dialogInfo()?.unresolvedConflicts}>
        <DialogNotice tone="neutral"><Txt size="small" tone="2">{t("git.action.mergeFullIndex")}</Txt></DialogNotice>
      </If>
      <If when={git.result()}>
        {(failure) => (
          <If when={!hookFailureShown(failure()) || (!git.progress().some((action) => action.lines.length > 0) && Boolean(failure().stdout || failure().stderr))}>
          <DialogNotice tone="error" title={hookFailureShown(failure()) ? undefined : errorText(failure())}>
            <If when={!git.progress().some((action) => action.lines.length > 0)}>
              <CommandOutput result={failure()} />
            </If>
          </DialogNotice>
          </If>
        )}
      </If>
    </Dialog>
  );
}
