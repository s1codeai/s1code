import { cleanup, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { shortPath, workspaceName } from "../../shared/names";
import { openWorkbench } from "../../shared/panes";
import { canWriteSourceControl, isOnline, projectOf, threadOf } from "../../store/session";
import type { BranchEntryView, BranchFailure, ThreadRef, ThreadView } from "../../store/types";
import { loadBranchPicker, pickBranch } from "../../store/workbench";
import { Button } from "../../ui/Button";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Popover, popupHeightAbove, type PopoverAnchor } from "../../ui/Popover";
import { popupMargin } from "../../ui/layout";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { canMoveToWorktree, moveThreadToWorktree } from "../sidebar/worktree";
import { availableCheckout, summaryOf } from "./git";

type PickerTarget = ThreadRef & { anchor: symbol | null };
const target = signal<PickerTarget | null>(null);
const contextTarget = signal<ThreadRef | null>(null);
const createItem = "create";
const moreItem = "more";
const refreshItem = "refresh";
const prItem = "pull-request";
const branchRowFrame = "h-8 w-full min-w-0 flex-row items-center gap-2";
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
  return thread.branchPickerEnabled && canWriteSourceControl(thread);
}

export function openBranchPicker(thread: ThreadView) {
  if (canOpenBranchPicker(thread)) target.set({ envId: thread.envId, threadId: thread.threadId, anchor: null });
}

export function requestAnchoredBranchPicker(thread: ThreadView) {
  if (canOpenBranchPicker(thread)) contextTarget.set({ envId: thread.envId, threadId: thread.threadId });
}

async function choose(thread: ThreadRef, name: string, create: boolean): Promise<boolean> {
  try {
    const action = await pickBranch(thread, name, create);
    if (!action.error) return true;
    showToast(action.reason ? branchFailures[action.reason] : () => failureText(action.error), { tone: "error" });
  } catch {
    showToast(() => t("failure.generic"), { tone: "error" });
  }
  return false;
}

function BranchRow(props: { entry: BranchEntryView }) {
  const badge = () => {
    const { current, otherWorktree, remote, defaultBranch } = props.entry;
    if (current) return t("branchPicker.current");
    if (otherWorktree) return t("details.checkout.worktree");
    if (remote) return t("branchPicker.remote");
    return defaultBranch ? t("branchPicker.default") : undefined;
  };
  return (
    <ContextMenu
      trigger={<View testID={`branch-picker-ref-${props.entry.name}`} class={branchRowFrame}>
        <Icon name="branch" size={16} tone="3" />
        <Txt grow lines={1} middle>{props.entry.name}</Txt>
        <If when={badge()}>
          {(label) => <View class="shrink-0 rounded-sm bg-surface-2 px-1.5"><Txt size="kbd" tone="3">{label()}</Txt></View>}
        </If>
      </View>}
    >
      <MenuItem testID="branch-picker-copy" icon="copy" label={t("details.copyBranch")} onSelect={() => copyText(props.entry.name)} />
    </ContextMenu>
  );
}

function ActionRow(props: { testID: string; icon?: IconName; label: string }) {
  return (
    <View class={branchRowFrame} testID={props.testID}>
      <If when={props.icon} else={<View class="w-4 shrink-0" />}>{(name) => <Icon name={name()} size={16} tone="3" />}</If>
      <Txt lines={1} shrink>{props.label}</Txt>
    </View>
  );
}

function Picker(props: { checkout: ThreadRef; anchored?: boolean; maxHeight?: number; close: () => void }) {
  const query = signal("");
  const thread = () => threadOf(props.checkout.threadId, props.checkout.envId);
  const key = () => {
    const value = thread();
    return value && isOnline(value.envId)
      ? JSON.stringify([value.worktreePath, value.branchPickerName, value.gitStatus?.refsRevision, query()])
      : null;
  };
  const page = resource(key, async (snapshot, request) => ({
    key: snapshot,
    value: await loadBranchPicker(props.checkout, query(), false, request.refetching || !query().trim()),
  }));
  const refs = () => !page.loading() && page()?.key === key() ? page()?.value : undefined;
  const selecting = task(async (name: string, create: boolean) => {
    const active = thread();
    if (active && canOpenBranchPicker(active) && await choose(props.checkout, name, create)) props.close();
  });
  const loadMore = task(async () => {
    const current = key();
    if (!current) return;
    const next = await loadBranchPicker(props.checkout, query(), true, false);
    if (current !== key()) return;
    if (!next) showToast(() => failureText(null), { tone: "error" });
    else if (next.error) showToast(() => failureText(next.error), { tone: "error" });
    else page.mutate({ key: current, value: next });
  });
  const busy = () => {
    const active = thread();
    return !active || !canOpenBranchPicker(active) || selecting.busy();
  };
  const rows = () => refs()?.entries ?? [];
  const locals = () => rows().filter((entry) => !entry.remote);
  const remotes = () => rows().filter((entry) => entry.remote);
  const match = (id: string) => rows().find((entry) => refId(entry) === id);
  const newRef = () => refs()?.createCandidate;
  const prReference = () => refs()?.pullRequestReference;
  const project = () => projectOf(thread());
  const createLabel = () => t("branchPicker.create", { branch: newRef() ?? "" });
  const error = () => page.error() || refs()?.error;
  const refreshLabel = () => error() ? t("branchPicker.retry") : t("branchPicker.refresh");
  const items = (): CommandItem[] => [
    ...(prReference() && canOpenPullRequestThread(project())
      ? [{ id: prItem, label: t("prThread.open"), disabled: busy() }] : []),
    ...locals().map((entry) => ({ id: refId(entry), label: entry.name, group: t("branchPicker.localRefs"), disabled: busy() })),
    ...remotes().map((entry) => ({ id: refId(entry), label: entry.name, group: t("branchPicker.remoteRefs"), disabled: busy() })),
    ...(newRef() ? [{ id: createItem, label: createLabel(), disabled: busy() }] : []),
    ...(refs()?.hasMore
      ? [{ id: moreItem, label: t("branchPicker.more"), disabled: loadMore.busy() || selecting.busy() }]
      : []),
    ...(key() && !query().trim() && !page.loading() || error()
      ? [{ id: refreshItem, label: refreshLabel(), disabled: busy() || loadMore.busy() }] : []),
  ];
  const emptyText = () => {
    if (!key()) return t("failure.disconnected");
    return refs()?.invalidQuery ? t("branchPicker.error.invalid") : t("branchPicker.empty");
  };
  const actionRow = (id: string) => {
    if (id === prItem) return <ActionRow testID="branch-picker-pull-request" icon="pull-request" label={t("prThread.open")} />;
    if (id === createItem) return <ActionRow testID="branch-picker-create" label={createLabel()} />;
    if (id === moreItem) return <ActionRow testID="branch-picker-more" label={t("branchPicker.more")} />;
    return <ActionRow testID="branch-picker-refresh" icon="refresh" label={refreshLabel()} />;
  };
  return (
    <CommandPalette
      open
      anchored={props.anchored}
      maxHeight={props.maxHeight}
      testID={props.anchored ? "branch-picker-popover" : "branch-picker-dialog"}
      listTestID="branch-picker-commands"
      items={items()}
      query={query()}
      filterable={false}
      separated
      loading={page.loading()}
      placeholder={t("branchPicker.search")}
      accessibilityLabel={t("branchPicker.switch")}
      empty={<Txt tone={refs()?.invalidQuery ? "warning" : "3"}>{emptyText()}</Txt>}
      onOpenChange={(open) => { if (!open) props.close(); }}
      onQueryChange={(value) => query.set(value)}
      renderItem={(item) => (
        <If when={match(item.id)} else={actionRow(item.id)}>
          {(entry) => <BranchRow entry={entry()} />}
        </If>
      )}
      onSelect={(id) => {
        if (id === refreshItem) page.refetch();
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
  return <If when={target()?.anchor === null ? target() : null}>
    {(value) => <Picker checkout={value()} close={() => { if (target() === value()) target.set(null); }} />}
  </If>;
}

export function BranchPopover(props: { thread: ThreadView; trigger: JSX.Element; placement: "top" | "bottom"; fromContext?: boolean; composerAnchor?: PopoverAnchor }) {
  const anchor = Symbol();
  const active = () => {
    const current = target();
    return current?.anchor === anchor && current.envId === props.thread.envId && current.threadId === props.thread.threadId
      ? current : null;
  };
  const close = () => { if (target()?.anchor === anchor) target.set(null); };
  const open = (value: boolean) => {
    if (!value) close();
    else if (canOpenBranchPicker(props.thread)) {
      target.set({ envId: props.thread.envId, threadId: props.thread.threadId, anchor });
    }
  };
  cleanup(close);
  watch(() => [props.thread.envId, props.thread.threadId, contextTarget()] as const, ([envId, threadId, requested]) => {
    if (target()?.anchor === anchor && !active()) close();
    if (props.fromContext && requested?.envId === envId && requested.threadId === threadId) {
      contextTarget.set(null);
      open(true);
    }
  });
  return (
    <Popover open={active() !== null} placement={props.placement} anchor={props.composerAnchor?.view} onOpenChange={open} trigger={props.trigger}>
      <If when={active()}>
        {(checkout) => <Picker checkout={checkout()} anchored maxHeight={popupHeightAbove(props.composerAnchor, popupMargin())} close={close} />}
      </If>
    </Popover>
  );
}

function CheckoutMenu(props: { thread: ThreadView; path: string }) {
  const repo = () => props.thread.gitStatus || summaryOf(props.thread)?.repo;
  const branch = () => props.thread.gitStatus ? props.thread.gitStatus.branch : summaryOf(props.thread)?.branch;
  const linked = () => Boolean(props.thread.worktreePath);
  return (
    <Menu placement="top" width="details" label={t("details.checkout.menu")} trigger={
      <If when={props.thread.branchPickerAvailable} else={
        <MenuTrigger variant="toolbar" icon="folder" label={workspaceName(projectOf(props.thread))} testID="details-checkout-options" />
      }>
        <MenuIconTrigger size={20} icon="chevron-down" iconSize={12} testID="details-checkout-options" />
      </If>
    }>
      <MenuNote text={shortPath(props.path)} />
      <If when={repo()}>
        <MenuItem testID="details-checkout-local" checkable checked={!linked()} disabled={linked()} label={t("details.checkout.local")} />
        <MenuItem testID="details-checkout-worktree" checkable checked={linked()}
          disabled={!linked() && !canMoveToWorktree(props.thread)}
          label={linked() ? t("details.checkout.worktree") : t("worktree.move")}
          onSelect={() => { if (!linked()) void moveThreadToWorktree(props.thread); }} />
        <MenuSeparator />
        <MenuItem icon="commit" label={t("workbench.history")} testID="details-open-history" onSelect={() => openWorkbench("history")} />
      </If>
      <MenuItem icon="copy" label={t("workspace.copyPath")} testID="details-location-copy" onSelect={() => copyText(props.path)} />
      <If when={branch()}>
        {(name) => <MenuItem icon="branch" label={t("details.copyBranch")} testID="checkout-copy-branch" onSelect={() => copyText(name())} />}
      </If>
    </Menu>
  );
}

export function BranchStatus(props: { thread: ThreadView; testID: string; main: boolean; composerAnchor?: PopoverAnchor }) {
  const checkout = () => props.main ? availableCheckout(props.thread) : undefined;
  return (
    <View class="min-w-0 shrink flex-row items-center" testID={props.main ? "details-checkout" : undefined}>
      <If when={props.thread.branchPickerAvailable}>
        <BranchPopover thread={props.thread} placement="top" composerAnchor={props.composerAnchor} fromContext trigger={
          <View testID={props.testID} accessibilityLabel={t("branchPicker.switch")}
            class="h-6 min-w-0 shrink flex-row items-center gap-1 rounded-sm px-1.5 hover:bg-surface-2"
            classList={{ "opacity-40": !canOpenBranchPicker(props.thread) }}>
            <Icon name="branch" size={14} tone="3" />
            <Txt size="small" shrink tone="3" lines={1} middle>{props.thread.branchPickerName ?? t("envbar.detached")}</Txt>
            <If when={!checkout()}><Icon name="chevron-down" size={12} tone="4" /></If>
          </View>
        } />
      </If>
      <If when={checkout()}>{(path) => <CheckoutMenu thread={props.thread} path={path()} />}</If>
    </View>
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
    <NoticeSlot when={key() && key() === revealed() && key() !== dismissed() ? drift() : null} identity={props.thread.threadId}>
      {(branch) => (
        <Notice
          icon="branch"
          title={t("branchPicker.changed", { branch: branch().previous })}
          testID="branch-drift"
          actions={<Button label={t("branchPicker.restore")} testID="branch-drift-restore" disabled={!canOpenBranchPicker(props.thread)} busy={restore.busy()} onPress={() => void restore()} />}
          dismiss={{ label: t("branchPicker.dismiss"), onPress: () => dismissed.set(key()) }}
        />
      )}
    </NoticeSlot>
  );
}
