import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { DiffCounts } from "../../shared/DiffCounts";
import { copyText } from "../../shared/feedback";
import { detailsRowVisible } from "../../shared/layout";
import { shortRef } from "../../shared/names";
import { openWorkbench } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { gitDiff } from "../../store/workbench";
import { watch } from "../../lib/reactive";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { glide } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import { SummaryBody, SummaryFooter, SummaryItem, SummaryLine } from "./DetailsParts";
import { baseName } from "../thread/paths";
import { fileTotals, ignoreWhitespace, requestDiffScope, selectDiffBase } from "./diff";
import { GitActionButton, GitInSummary, hasGitAction, ThreadGit } from "./GitActions";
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

const previews = signal<Map<string, Awaited<ReturnType<typeof gitDiff>>>>(new Map());

export function ChangesSummary(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  const checkout = () => {
    const thread = props.thread;
    if (!summary()?.repo || !isOnline(thread.envId) || thread.worktreeRecovery || thread.worktreeSetup) return null;
    return JSON.stringify([threadKey(thread), rootOf(thread)]);
  };
  const key = () => {
    const target = checkout();
    return target === null ? null : JSON.stringify([target, comparisonBase(props.thread), ignoreWhitespace(), gitRevision()]);
  };
  const preview = resource(key, async (target) => {
    const base = comparisonBase(props.thread);
    const view = await gitDiff(props.thread, {
      scope: base ? "base" : "uncommitted", base, ignoreWhitespace: ignoreWhitespace(), statOnly: true,
    });
    return { checkout: (JSON.parse(target) as [string])[0], view };
  });
  watch(preview, (loaded) => {
    if (loaded) previews.update((current) => new Map(current).set(loaded.checkout, loaded.view));
  });
  const current = () => {
    const target = checkout();
    return target === null ? undefined : previews().get(target);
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
  const flow = glide(() => note() ?? [files().length, ...visible().map((file) => file.path)].join("\n"), checkout, "smooth");
  const retryable = () => isOnline(props.thread.envId) && Boolean(summary()?.error || preview.error() || current()?.error);
  const branch = () => detailsRowVisible("branch") ? summary()?.branch : undefined;
  const controls = ThreadGit();
  const inSummary = GitInSummary();
  const git = () => inSummary() && detailsRowVisible("git") && controls && hasGitAction(controls) ? controls : null;
  return (
    <>
      <SummaryBody ref={flow} testID="changes-summary">
        <If when={note()} else={
          <>
            <Each of={visible()} key={(file) => file.path}>
              {(file) => (
                <SummaryItem label={file().path} testID={`changes-summary-file-${file().path}`}
                  onPress={() => openChanges(props.thread, file().path)}>
                  <FileIcon path={file().path} size={14} />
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
      <If when={branch() || files().length > 0 || git()}>
        <SummaryFooter>
          <View class="h-6 min-w-0 shrink flex-row" classList={{ "min-w-[56px]": Boolean(branch() && git()) }}>
            <If when={branch()}>
              {(name) => <Pressable shape="link" label={t("details.copyBranch")} testID="details-copy-branch" onPress={() => copyText(name())}>
                <View class="h-6 min-w-0 shrink flex-row items-center gap-1">
                  <Icon name="branch" size={14} tone="3" />
                  <Txt size="small" tone="3" hoverTone="1" shrink lines={1} middle>{name()}</Txt>
                  <If when={!git() && syncText(props.thread)}>{(text) => <Txt size="small" tone="3" tabular>{text()}</Txt>}</If>
                </View>
              </Pressable>}
            </If>
          </View>
          <View class="min-w-0 flex-1" />
          <If when={git()} else={
            <If when={files().length > 0}><DiffCounts added={totals().added} removed={totals().removed} showZero /></If>
          }>
            {(value) => <GitActionButton controls={value()} scope="tools" tight />}
          </If>
        </SummaryFooter>
      </If>
    </>
  );
}
