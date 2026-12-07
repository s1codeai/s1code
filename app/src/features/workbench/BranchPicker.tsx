import { resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { isOnline, projectOf, threadOf } from "../../store/session";
import type { BranchEntryView, BranchFailure, ThreadRef, ThreadView } from "../../store/types";
import { loadBranchPicker, pickBranch } from "../../store/workbench";
import { Button } from "../../ui/Button";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Popover } from "../../ui/Popover";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";

const target = signal<ThreadRef | null>(null);
const contextTarget = signal<ThreadRef | null>(null);
const createItem = "create";
const moreItem = "more";
const retryItem = "retry";
const prItem = "pull-request";
const refId = (entry: BranchEntryView) => `ref:${entry.remote ? "remote:" : "local:"}${entry.name}`;

const branchFailures: Record<BranchFailure, () => string> = {
  branchAlreadyExists: () => t("branchPicker.error.exists"),
  branchCheckedOutInWorktree: () => t("branchPicker.error.checkedOut"),
  checkoutWouldOverwriteChanges: () => t("branchPicker.error.localChanges"),
  commandFailed: () => t("branchPicker.error.checkout"),
  configLocked: () => t("branchPicker.error.configLocked"),
  invalidRefName: () => t("branchPicker.error.invalid"),
  refNameConflict: () => t("branchPicker.error.conflict"),
  refNotFound: () => t("branchPicker.error.notFound"),
};

export function canOpenBranchPicker(thread: ThreadView): boolean {
  return thread.branchPickerEnabled && isOnline(thread.envId);
}

export function openBranchPicker(thread: ThreadView) {
  if (canOpenBranchPicker(thread)) target.set({ envId: thread.envId, threadId: thread.threadId });
}

export function requestAnchoredBranchPicker(thread: ThreadView) {
  if (canOpenBranchPicker(thread)) contextTarget.set({ envId: thread.envId, threadId: thread.threadId });
}

async function choose(thread: ThreadRef, name: string, create: boolean): Promise<boolean> {
  try {
    const action = await pickBranch(thread, name, create);
    if (!action.error) return true;
    showToast(action.reason ? branchFailures[action.reason] : () => failureText(action.error));
  } catch {
    showToast(() => t("failure.generic"));
  }
  return false;
}

function BranchRow(props: { entry: BranchEntryView }) {
  return (
    <ContextMenu
      trigger={<View testID={`branch-picker-ref-${props.entry.name}`} class="h-8 w-full min-w-0 flex-row items-center gap-2">
        <Icon name="branch" size={14} tone="3" />
        <Txt lines={1} grow>{props.entry.name}</Txt>
        <If when={props.entry.otherWorktree}>
          <Txt size="small" tone="4">{t("details.checkout.worktree")}</Txt>
        </If>
        <If when={props.entry.current}><Icon name="check" size={12} tone="3" /></If>
      </View>}
    >
      <MenuItem testID="branch-picker-copy" icon="copy" label={t("details.copyBranch")} onSelect={() => copyText(props.entry.name)} />
    </ContextMenu>
  );
}

function Picker(props: { checkout: ThreadRef; anchored?: boolean; close: () => void }) {
  const query = signal("");
  const thread = () => threadOf(props.checkout.threadId, props.checkout.envId);
  const key = () => {
    const value = thread();
    return value && isOnline(value.envId)
      ? JSON.stringify([value.worktreePath, value.branchPickerName, value.gitStatus?.refsRevision, query()])
      : null;
  };
  const page = resource(key, (_, request) => loadBranchPicker(props.checkout, query(), false, request.refetching || !query().trim()));
  const selecting = task(async (name: string, create: boolean) => {
    const active = thread();
    if (active && canOpenBranchPicker(active) && await choose(props.checkout, name, create)) props.close();
  });
  const loadMore = task(async () => {
    const current = key();
    const next = await loadBranchPicker(props.checkout, query(), true, false);
    if (current !== key() || !next) return;
    if (next.error) showToast(() => failureText(next.error));
    else page.mutate(next);
  });
  const busy = () => {
    const active = thread();
    return !active || !canOpenBranchPicker(active) || selecting.busy();
  };
  const rows = () => key() && !page.loading() ? page()?.entries ?? [] : [];
  const match = (id: string) => rows().find((entry) => refId(entry) === id);
  const newRef = () => key() && !page.loading() ? page()?.createCandidate : null;
  const prReference = () => key() && !page.loading() ? page()?.pullRequestReference : null;
  const project = () => projectOf(thread());
  const createLabel = () => t("branchPicker.create", { branch: newRef() ?? "" });
  const error = () => page.error() || page()?.error;
  const items = (): CommandItem[] => [
    ...(prReference() && canOpenPullRequestThread(project())
      ? [{ id: prItem, label: t("prThread.open"), disabled: busy() }] : []),
    ...rows().map((entry) => ({ id: refId(entry), label: entry.name, disabled: busy(), checked: entry.current })),
    ...(newRef() ? [{ id: createItem, label: createLabel(), disabled: busy() }] : []),
    ...(key() && !page.loading() && page()?.hasMore
      ? [{ id: moreItem, label: t("branchPicker.more"), disabled: loadMore.busy() || selecting.busy() }]
      : []),
    ...(error() ? [{ id: retryItem, label: t("branchPicker.retry"), disabled: !key() }] : []),
  ];
  const actionRow = (id: string) => {
    if (id === prItem) return (
      <View class="flex-row items-center gap-2" testID="branch-picker-pull-request">
        <Icon name="pull-request" size={14} tone="3" />
        <Txt lines={1}>{t("prThread.open")}</Txt>
      </View>
    );
    if (id === createItem) return <Txt testID="branch-picker-create" lines={1}>{createLabel()}</Txt>;
    if (id === moreItem) return <Txt testID="branch-picker-more" lines={1}>{t("branchPicker.more")}</Txt>;
    return <Txt testID="branch-picker-retry" lines={1}>{t("branchPicker.retry")}</Txt>;
  };
  return (
    <CommandPalette
      open
      anchored={props.anchored}
      testID={props.anchored ? "branch-picker-popover" : "branch-picker-dialog"}
      listTestID="branch-picker-commands"
      items={items()}
      query={query()}
      filterable={false}
      loading={page.loading()}
      placeholder={t("branchPicker.search")}
      accessibilityLabel={t("branchPicker.switch")}
      empty={<Txt tone="3">{key() ? t("branchPicker.empty") : t("failure.disconnected")}</Txt>}
      onOpenChange={(open) => { if (!open) props.close(); }}
      onQueryChange={(value) => query.set(value)}
      renderItem={(item) => (
        <If when={match(item.id)} else={actionRow(item.id)}>
          {(entry) => <BranchRow entry={entry()} />}
        </If>
      )}
      onSelect={(id) => {
        if (id === retryItem) page.refetch();
        else if (id === moreItem) void loadMore();
        else if (id === prItem) {
          const source = project();
          if (source && prReference()) {
            const reference = query();
            props.close();
            openPullRequestThread(source, reference);
          }
        }
        else {
          const name = id === createItem ? newRef() : match(id)?.name;
          if (name) void selecting(name, id === createItem);
        }
      }}
    />
  );
}

export function BranchPickerHost() {
  return <If when={target()}>{(value) => <Picker checkout={value()} close={() => target.set(null)} />}</If>;
}

export function BranchPopover(props: { thread: ThreadView; trigger: JSX.Element; placement: "top" | "bottom"; fromContext?: boolean }) {
  const active = signal<ThreadRef | null>(null);
  const open = (value: boolean) => {
    if (!value) {
      active.set(null);
    } else if (canOpenBranchPicker(props.thread)) {
      active.set({ envId: props.thread.envId, threadId: props.thread.threadId });
    }
  };
  watch(() => [props.thread.envId, props.thread.threadId, contextTarget()] as const, ([envId, threadId, requested]) => {
    if (props.fromContext && requested?.envId === envId && requested.threadId === threadId) {
      contextTarget.set(null);
      open(true);
    }
  });
  return (
    <Popover
      open={active()?.threadId === props.thread.threadId && active()?.envId === props.thread.envId}
      placement={props.placement}
      onOpenChange={open}
      trigger={props.trigger}
    >
      <If when={active()}>{(checkout) => <Picker checkout={checkout()} anchored close={() => open(false)} />}</If>
    </Popover>
  );
}

export function BranchStatus(props: { thread: ThreadView; testID: string }) {
  return (
    <BranchPopover thread={props.thread} placement="top" fromContext trigger={
      <View testID={props.testID} accessibilityLabel={t("branchPicker.switch")}
        class="h-6 min-w-0 flex-row items-center gap-1 rounded-sm px-1.5 hover:bg-surface-2"
        classList={{ "opacity-40": !canOpenBranchPicker(props.thread) }}>
        <Icon name="branch" size={14} tone="3" />
        <Txt size="small" lines={1} shrink tone="3">{props.thread.branchPickerName ?? t("envbar.detached")}</Txt>
        <Icon name="chevron-down" size={12} tone="4" />
      </View>
    } />
  );
}

export function BranchDrift(props: { thread: ThreadView; draft: string }) {
  const revealed = signal("");
  const dismissed = signal("");
  const drift = () => props.thread.branchDrift;
  const key = () => {
    const value = drift();
    return value ? JSON.stringify([props.thread.threadId, value.previous, value.current]) : "";
  };
  watch(() => [key(), props.draft.trim()] as const, ([value, draft]) => {
    if (value && draft) revealed.set(value);
    else if (revealed() !== value) revealed.set("");
  });
  const restore = task(async () => {
    const previous = drift()?.previous;
    if (previous) await choose(props.thread, previous, false);
  });
  return (
    <If when={key() && key() === revealed() && key() !== dismissed() ? drift() : null}>
      {(branch) => (
        <View testID="branch-drift" class="min-w-0 flex-row flex-wrap items-center gap-2 rounded-md border border-line-1 bg-raised px-2.5 py-1">
          <Icon name="branch" tone="3" />
          <Txt grow shrink tone="2">{t("branchPicker.changed", { branch: branch().previous })}</Txt>
          <Button label={t("branchPicker.restore")} testID="branch-drift-restore" disabled={!canOpenBranchPicker(props.thread)} busy={restore.busy()} onPress={() => void restore()} />
          <IconButton icon="close" size={24} label={t("branchPicker.dismiss")} onPress={() => dismissed.set(key())} />
        </View>
      )}
    </If>
  );
}
