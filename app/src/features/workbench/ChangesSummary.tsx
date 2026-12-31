import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { DiffCounts } from "../../shared/DiffCounts";
import { diffPrefs } from "../../shared/diffPrefs";
import { detailsRowVisible } from "../../shared/layout";
import { shortRef } from "../../shared/names";
import { openFileInWorkbench, openWorkbench } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { gitDiff } from "../../store/workbench";
import { task, watch } from "../../lib/reactive";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { ContextMenu } from "../../ui/Menu";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";
import { IconButton } from "../../ui/IconButton";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import { byWeight, changedFolders, type ChangedFile, type ChangedFolder } from "./changedFolders";
import { ChangesFooter } from "./ChangesFooter";
import { SummaryBody, SummaryIcon, SummaryItem, SummaryLine } from "./DetailsParts";
import { baseName } from "../thread/paths";
import { requestDiffScope, selectDiffBase } from "./diff";
import { ChangedFileItems } from "./FileItems";
import { hasGitAction, ThreadGit } from "./GitActions";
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

function shownBase(thread: ThreadView) {
  return thread.gitStatus?.dirtyFiles ? undefined : comparisonBase(thread);
}

function shownCount(thread: ThreadView) {
  return shownBase(thread) ? summaryOf(thread)?.againstBase.files : thread.gitStatus?.dirtyFiles;
}

export function changesNote(thread: ThreadView) {
  if (!summaryOf(thread)?.repo) return undefined;
  const base = shownBase(thread);
  const count = shownCount(thread) ?? 0;
  if (!base && !count) return undefined;
  return [base ? t("details.against", { base: shortRef(base) }) : t("details.uncommitted"), count > 0 ? tn("tools.files", count) : undefined]
    .filter(Boolean).join(" · ");
}

export function openChanges(thread: ThreadView, file?: string) {
  const current = currentThread();
  if (!current || threadKey(current) !== threadKey(thread) || rootOf(current) !== rootOf(thread)) return;
  const base = shownBase(thread);
  if (base) selectDiffBase(thread, base);
  requestDiffScope(base ? "base" : "uncommitted");
  openWorkbench("changes", file);
}

export function changeLines(thread: ThreadView) {
  const status = thread.gitStatus;
  return shownBase(thread) ? status?.branchChanges?.lines : status?.workingTree;
}

export function ChangeCounts(props: { thread: ThreadView; small?: boolean }) {
  const lines = () => changeLines(props.thread);
  return (
    <If when={(lines()?.insertions ?? 0) + (lines()?.deletions ?? 0) > 0}>
      <DiffCounts added={lines()?.insertions ?? 0} removed={lines()?.deletions ?? 0} small={props.small} />
    </If>
  );
}

const SHOWN_FILES = 6;
const SHOWN_FOLDERS = 5;
const GROUPED_AT = 20;

type Listed = ChangedFile & { status?: string };

const previews = signal<Map<string, Awaited<ReturnType<typeof gitDiff>>>>(new Map());

function FileLine(props: { thread: ThreadView; file: Listed }) {
  const folder = () => props.file.path.slice(0, Math.max(0, props.file.path.lastIndexOf("/")));
  const line = () => (
    <SummaryItem label={props.file.path} testID={`changes-summary-file-${props.file.path}`}
      onPress={() => openChanges(props.thread, props.file.path)}>
      <SummaryIcon><FileIcon path={props.file.path} size={16} /></SummaryIcon>
      <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
        <Txt lines={1} middle shrink>{baseName(props.file.path)}</Txt>
        <If when={folder()}><View class="min-w-0 flex-1"><Txt size="small" tone="4" lines={1} ellipsisStart>{folder()}</Txt></View></If>
      </View>
      <If when={props.file.status === "conflicted"} else={<DiffCounts added={props.file.additions} removed={props.file.deletions} small />}>
        <Txt size="small" tone="warning">{t("git.action.conflictedFile")}</Txt>
      </If>
    </SummaryItem>
  );
  return (
    <ContextMenu trigger={line()}>
      <ChangedFileItems path={props.file.path} deleted={props.file.status === "deleted"}
        subject={{ kind: "workspace", envId: props.thread.envId, threadId: props.thread.threadId, path: props.file.path }}
        open={() => openFileInWorkbench(props.file.path)} />
    </ContextMenu>
  );
}

function FolderLine(props: { thread: ThreadView; folder: ChangedFolder }) {
  const name = () => props.folder.path || t("changes.root");
  return (
    <SummaryItem label={name()} testID={`changes-summary-folder-${props.folder.path}`} onPress={() => openChanges(props.thread, props.folder.first)}>
      <SummaryIcon><Icon name="folder" size={16} tone="3" /></SummaryIcon>
      <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
        <Txt lines={1} ellipsisStart shrink>{name()}</Txt>
        <Txt size="small" tone="4" tabular>{String(props.folder.files)}</Txt>
      </View>
      <DiffCounts added={props.folder.additions} removed={props.folder.deletions} small />
    </SummaryItem>
  );
}

export function ChangesSummary(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  const checkout = () => {
    const thread = props.thread;
    if (!summary()?.repo || thread.worktreeRecovery || thread.worktreeSetup) return null;
    return JSON.stringify([threadKey(thread), rootOf(thread)]);
  };
  const slot = () => {
    const target = checkout();
    return target === null ? null : JSON.stringify([target, shownBase(props.thread) ?? null]);
  };
  const key = () => {
    const target = slot();
    return target === null || !isOnline(props.thread.envId) ? null : JSON.stringify([target, diffPrefs().ignoreWhitespace, gitRevision()]);
  };
  const preview = resource(key, async (target) => {
    const [saved] = JSON.parse(target) as [string];
    const [, base] = JSON.parse(saved) as [string, string | null];
    const view = await gitDiff(props.thread, {
      scope: base ? "base" : "uncommitted", base: base ?? undefined, ignoreWhitespace: diffPrefs().ignoreWhitespace, statOnly: true,
    });
    return { slot: saved, view };
  });
  watch(preview, (loaded) => {
    if (loaded) previews.update((current) => new Map(current).set(loaded.slot, loaded.view));
  });
  const current = () => {
    const target = slot();
    return target === null ? undefined : previews().get(target);
  };
  const files = computed<Listed[] | undefined>(() => {
    const listed: Listed[] | undefined = current()?.files;
    return listed && byWeight(listed);
  });
  const grouped = () => (files()?.length ?? 0) > GROUPED_AT;
  const folders = computed(() => grouped() ? changedFolders(files() ?? [], SHOWN_FOLDERS) : []);
  const visible = computed(() => grouped() ? [] : (files() ?? []).slice(0, SHOWN_FILES));
  const rest = () => {
    const listed = grouped() ? folders().reduce((sum, folder) => sum + folder.files, 0) : visible().length;
    return (files()?.length ?? 0) - listed;
  };
  const expected = () => shownCount(props.thread);
  const placeholders = () => {
    const count = expected() ?? 3;
    return files() ? [] : Array.from({ length: count > GROUPED_AT ? SHOWN_FOLDERS + 1 : Math.min(count, SHOWN_FILES + 1) }, (_, row) => row);
  };
  const note = () => {
    if (!rootOf(props.thread) || isScratchThread(props.thread)) return t("new.noWorkspace");
    if (props.thread.worktreeSetup) return stageTexts[props.thread.worktreeSetup]();
    if (props.thread.worktreeRecovery) return worktreeMessages[props.thread.worktreeRecovery]();
    if (props.thread.worktreeRemoved) return t("thread.worktreeUnavailable");
    const listed = files();
    if (listed?.length) return undefined;
    if (!isOnline(props.thread.envId)) return t("failure.disconnected");
    if (summary()?.error || preview.error() || current()?.error) return t("diff.unavailable");
    if (summary()?.repo === false) return t("diff.notRepo");
    return listed || expected() === 0 ? t("tools.noChanges") : undefined;
  };
  const retryable = () => isOnline(props.thread.envId) && Boolean(summary()?.error || preview.error() || current()?.error);
  const again = task(async () => {
    await refreshGit(props.thread);
    if (preview.error() || current()?.error) await preview.refetch();
  });
  const controls = ThreadGit();
  const git = () => detailsRowVisible("git") && controls && hasGitAction(controls) ? controls : null;
  return (
    <>
      <SummaryBody testID="changes-summary">
        <If when={note()} else={
          <>
            <Each of={placeholders()}>
              {() => <SummaryLine><SkeletonIcon /><SkeletonBar class="h-2 w-28" fill="soft" /></SummaryLine>}
            </Each>
            <Each of={folders()} key={(folder) => folder.path}>
              {(folder) => <FolderLine thread={props.thread} folder={folder()} />}
            </Each>
            <Each of={visible()} key={(file) => file.path}>
              {(file) => <FileLine thread={props.thread} file={file()} />}
            </Each>
            <If when={rest() > 0}>
              <SummaryItem label={t("details.viewDiff")} testID="changes-summary-more" onPress={() => openChanges(props.thread)}>
                <SummaryIcon />
                <Txt size="small" tone="3" grow lines={1}>{t("tools.more", { count: rest() })}</Txt>
              </SummaryItem>
            </If>
          </>
        }>
          {(text) => <SummaryLine>
            <Txt tone="3" grow size="small" lines={2}>{text()}</Txt>
            <If when={retryable()}>
              <IconButton icon="refresh" size="small" label={t("diff.refresh")} busy={again.busy()} testID="changes-summary-retry" onPress={() => void again()} />
            </If>
          </SummaryLine>}
        </If>
      </SummaryBody>
      <If when={git()}>{(value) => <ChangesFooter thread={props.thread} controls={value()} />}</If>
    </>
  );
}
