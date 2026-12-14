import { computed, resource, View } from "nsh";
import { t } from "nsh/i18n";
import { DiffCounts } from "../../shared/DiffCounts";
import { copyText } from "../../shared/feedback";
import { detailsRowVisible, dismissTools } from "../../shared/layout";
import { shortRef } from "../../shared/names";
import { openWorkbench } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { canWriteSourceControl, isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { gitDiff } from "../../store/workbench";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { glide } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import { SummaryBody, SummaryFooter, SummaryItem, SummaryLine } from "./DetailsParts";
import { baseName } from "../thread/paths";
import { fileTotals, ignoreWhitespace, requestDiffScope, selectDiffBase } from "./diff";
import { requestCommit } from "./gitFlow";
import { Button } from "../../ui/Button";
import { syncText } from "./OpenInSummary";
import { gitRevision, refreshGit, summaryOf } from "./git";

function comparisonBase(thread: ThreadView) {
  const summary = summaryOf(thread);
  if (summary) {
    if (!summary.repo || !summary.baseRef || !summary.againstBase.files) return undefined;
    return shortRef(summary.baseRef) === summary.branch ? undefined : summary.baseRef;
  }
  const branch = thread.gitStatus?.branchChanges;
  if (!branch?.baseRef || branch.lines.insertions + branch.lines.deletions === 0) return undefined;
  return shortRef(branch.baseRef) === thread.gitStatus?.branch ? undefined : branch.baseRef;
}

export function changesNote(thread: ThreadView) {
  if (!summaryOf(thread)?.repo) return undefined;
  const base = comparisonBase(thread);
  return base ? t("details.against", { base: shortRef(base) }) : t("details.uncommitted");
}

export function openChanges(thread: ThreadView, file?: string) {
  const current = currentThread();
  if (!current || threadKey(current) !== threadKey(thread) || rootOf(current) !== rootOf(thread)) return;
  const base = comparisonBase(thread);
  if (base) selectDiffBase(thread, base);
  requestDiffScope(base ? "base" : "uncommitted");
  openWorkbench("changes", file);
}

export function changeLines(thread: ThreadView) {
  const status = thread.gitStatus;
  return comparisonBase(thread) ? status?.branchChanges?.lines : status?.workingTree;
}

const SHOWN_FILES = 5;

export function ChangesSummary(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  const comparison = () => {
    const thread = props.thread;
    if (!summary()?.repo || !isOnline(thread.envId) || thread.worktreeRecovery || thread.worktreeSetup) return null;
    return JSON.stringify([threadKey(thread), rootOf(thread), comparisonBase(thread), ignoreWhitespace()]);
  };
  const key = () => {
    const target = comparison();
    return target === null ? null : JSON.stringify([target, gitRevision()]);
  };
  const preview = resource(key, async (target) => {
    const base = comparisonBase(props.thread);
    const view = await gitDiff(props.thread, {
      scope: base ? "base" : "uncommitted", base, ignoreWhitespace: ignoreWhitespace(), statOnly: true,
    });
    return { comparison: (JSON.parse(target) as [string, number])[0], view };
  });
  const current = () => {
    const loaded = preview();
    return loaded && loaded.comparison === comparison() ? loaded.view : undefined;
  };
  const files = () => current()?.files ?? [];
  const visible = computed(() => files().slice(0, SHOWN_FILES));
  const duplicate = (path: string) => visible().some((file) => file.path !== path && baseName(file.path) === baseName(path));
  const totals = computed(() => fileTotals(files()));
  const note = () => {
    if (!rootOf(props.thread) || isScratchThread(props.thread)) return t("new.noWorkspace");
    if (props.thread.worktreeSetup) return stageTexts[props.thread.worktreeSetup]();
    if (props.thread.worktreeRecovery) return worktreeMessages[props.thread.worktreeRecovery]();
    if (props.thread.worktreeRemoved) return t("thread.worktreeUnavailable");
    if (!isOnline(props.thread.envId)) return t("failure.disconnected");
    if (summary()?.error || preview.error() || current()?.error) return t("diff.unavailable");
    if (summary()?.repo === false) return t("diff.notRepo");
    if (!current()) return t("diff.loading");
    return files().length ? undefined : t("tools.noChanges");
  };
  const flow = glide(() => note() ?? [files().length, ...visible().map((file) => file.path)].join("\n"), comparison, "smooth");
  const retryable = () => isOnline(props.thread.envId) && Boolean(summary()?.error || preview.error() || current()?.error);
  const branch = () => detailsRowVisible("branch") ? summary()?.branch : undefined;
  const committable = () => isOnline(props.thread.envId) && canWriteSourceControl(props.thread) && (props.thread.gitStatus?.dirtyFiles ?? 0) > 0;
  const commit = () => {
    dismissTools();
    openChanges(props.thread);
    requestCommit(threadKey(props.thread));
  };
  return (
    <>
      <SummaryBody ref={flow} testID="changes-summary">
        <If when={note()} else={
          <>
            <Each of={visible()} key={(file) => file.path}>
              {(file) => (
                <SummaryItem label={file().path} testID={`changes-summary-file-${file().path}`}
                  onPress={() => openChanges(props.thread, file().path)}>
                  <Icon name="file" size={14} tone="3" />
                  <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
                    <Txt lines={1} middle shrink>{baseName(file().path)}</Txt>
                    <If when={duplicate(file().path)}>
                      <Txt size="small" tone="4" lines={1} middle shrink>{file().path}</Txt>
                    </If>
                  </View>
                  <If when={file().status === "conflicted"} else={<DiffCounts added={file().additions} removed={file().deletions} />}>
                    <Txt size="small" tone="warning">{t("git.action.conflictedFile")}</Txt>
                  </If>
                </SummaryItem>
              )}
            </Each>
            <If when={files().length > visible().length}>
              <SummaryItem label={t("details.viewDiff")} testID="changes-summary-more" onPress={() => openChanges(props.thread)}>
                <View class="w-3.5" />
                <Txt size="small" tone="3" grow lines={1}>{t("tools.more", { count: files().length - visible().length })}</Txt>
              </SummaryItem>
            </If>
          </>
        }>
          {(text) => <SummaryLine>
            <Txt tone="3" grow size="small" lines={2}>{text()}</Txt>
            <If when={retryable()}>
              <Pressable shape="chip" label={t("diff.refresh")} onPress={() => refreshGit(props.thread)}>
                <Icon name="refresh" size={14} tone="3" />
              </Pressable>
            </If>
          </SummaryLine>}
        </If>
      </SummaryBody>
      <If when={branch() || files().length > 0}>
        <SummaryFooter>
          <View class="h-6 min-w-0 flex-1 flex-row">
            <If when={branch()}>
              {(name) => <Pressable shape="fill" label={t("details.copyBranch")} testID="details-copy-branch" onPress={() => copyText(name())}>
                <Icon name="branch" size={14} tone="3" />
                <Txt size="small" tone="3" hoverTone="1" shrink lines={1} middle>{name()}</Txt>
                <If when={syncText(props.thread)}>{(text) => <Txt size="small" tone="3" tabular>{text()}</Txt>}</If>
              </Pressable>}
            </If>
          </View>
          <If when={committable()} else={
            <If when={files().length > 0}><DiffCounts added={totals().added} removed={totals().removed} showZero /></If>
          }>
            <Button size="small" variant="solid" label={t("tools.commit")} testID="changes-summary-commit" onPress={commit} />
          </If>
        </SummaryFooter>
      </If>
    </>
  );
}
