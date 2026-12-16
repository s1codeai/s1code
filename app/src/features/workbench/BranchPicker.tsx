import { cleanup, computed, resource, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { canWriteSourceControl, isOnline, projectOf, threadKey, threadOf } from "../../store/session";
import type { BranchActionView, BranchEntryView, BranchFailure, BranchPickerView, ProjectView, ThreadRef, ThreadView } from "../../store/types";
import { loadBranchPicker, pickBranch } from "../../store/workbench";
import { Button } from "../../ui/Button";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Popover, popoverMargin, popoverRoom, type PopoverSide } from "../../ui/Popover";
import { ContextMenu, contextTriggerFrame, MenuItem } from "../../ui/Menu";
import { CapsuleControls } from "../../ui/styles";
import { Spinner } from "../../ui/motion";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";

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

export async function applyBranch(run: () => Promise<BranchActionView>): Promise<boolean> {
  try {
    const action = await run();
    if (!action.error) return true;
    showToast(action.reason ? branchFailures[action.reason] : () => failureText(action.error), { tone: "error" });
  } catch {
    showToast(() => t("failure.generic"), { tone: "error" });
  }
  return false;
}

const choose = (thread: ThreadRef, name: string, create: boolean) => applyBranch(() => pickBranch(thread, name, create));

function BranchRow(props: { entry: BranchEntryView; selected: boolean; pending: boolean }) {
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
        <If when={props.pending} else={<Icon name="branch" size={16} tone="3" />}>
          <Spinner size={16} testID="branch-picker-switching" label={t("branchPicker.switch")} />
        </If>
        <Txt grow lines={1} middle>{props.entry.name}</Txt>
        <If when={badge()}>
          {(label) => <View class="shrink-0 rounded-(--radius-glyph) bg-surface-2 px-1.5"><Txt size="kbd" tone="3">{label()}</Txt></View>}
        </If>
        <If when={props.selected}><Icon name="check" size={14} tone="2" /></If>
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

export type RefPaletteProps = {
  scope: string | null;
  revision?: string;
  load: (query: string, more: boolean, refresh: boolean) => Promise<BranchPickerView | null>;
  onChoose: (name: string, create: boolean, remote: boolean) => Promise<boolean>;
  locked: boolean;
  creatable: boolean;
  project?: ProjectView;
  selected?: (entry: BranchEntryView) => boolean;
  footer?: JSX.Element;
  anchored?: boolean;
  maxHeight?: number;
  testID: string;
  close: () => void;
};

export function RefPalette(props: RefPaletteProps) {
  const query = signal("");
  const checkout = computed(() => props.scope === null ? null : JSON.stringify([props.scope, props.revision]));
  const search = computed(() => props.scope === null ? null : JSON.stringify([props.scope, query()]));
  const key = computed(() => checkout() === null ? null : JSON.stringify([checkout(), query()]));
  let lastCheckout: string | null = null;
  const page = resource(key, async (_, request) => {
    const refresh = request.refetching || lastCheckout !== checkout();
    lastCheckout = checkout();
    return { search: search(), value: await props.load(query(), false, refresh) };
  });
  const refs = () => !page.error() && page()?.search === search() ? page()?.value : undefined;
  const selection = signal<string | null>(null);
  const active = latest();
  cleanup(() => { active(); });
  const selecting = task(async (id: string, name: string, remote: boolean) => {
    if (!props.scope || props.locked || (id === createItem && page.loading())) return;
    const current = active();
    selection.set(id);
    try {
      if (await props.onChoose(name, id === createItem, remote) && current()) props.close();
    } finally {
      if (current()) selection.set(null);
    }
  });
  const loadMore = task(async () => {
    const current = key();
    if (!current) return;
    const next = await props.load(query(), true, false);
    if (current !== key()) return;
    if (!next) showToast(() => failureText(null), { tone: "error" });
    else if (next.error) showToast(() => failureText(next.error), { tone: "error" });
    else page.mutate({ search: search(), value: next });
  });
  const busy = () => props.locked || selecting.busy();
  const updating = () => busy() || page.loading();
  const rows = () => refs()?.entries ?? [];
  const locals = () => rows().filter((entry) => !entry.remote);
  const remotes = () => rows().filter((entry) => entry.remote);
  const match = (id: string) => rows().find((entry) => refId(entry) === id);
  const newRef = () => props.creatable ? refs()?.createCandidate : undefined;
  const prReference = () => refs()?.pullRequestReference;
  const createLabel = () => t("branchPicker.create", { branch: newRef() ?? "" });
  const error = () => page.error() || refs()?.error;
  const refreshLabel = () => error() ? t("branchPicker.retry") : t("branchPicker.refresh");
  const items = (): CommandItem[] => [
    ...(prReference() && canOpenPullRequestThread(props.project)
      ? [{ id: prItem, label: t("prThread.open"), disabled: busy() }] : []),
    ...locals().map((entry) => ({ id: refId(entry), label: entry.name, group: t("branchPicker.localRefs"), disabled: busy() })),
    ...remotes().map((entry) => ({ id: refId(entry), label: entry.name, group: t("branchPicker.remoteRefs"), disabled: busy() })),
    ...(newRef() ? [{ id: createItem, label: createLabel(), disabled: updating() }] : []),
    ...(refs()?.hasMore
      ? [{ id: moreItem, label: t("branchPicker.more"), disabled: loadMore.busy() || updating() }]
      : []),
    ...(key() && !query().trim() && (refs() || !page.loading()) || error()
      ? [{ id: refreshItem, label: refreshLabel(), disabled: updating() || loadMore.busy() }] : []),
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
      testID={props.testID}
      listTestID="branch-picker-commands"
      items={items()}
      query={query()}
      filterable={false}
      separated
      loading={page.loading() && !refs()}
      placeholder={t("branchPicker.search")}
      accessibilityLabel={t("branchPicker.switch")}
      empty={<Txt tone={refs()?.invalidQuery ? "warning" : "3"}>{emptyText()}</Txt>}
      footer={props.footer}
      onOpenChange={(open) => { if (!open) props.close(); }}
      onQueryChange={(value) => query.set(value)}
      renderItem={(item) => (
        <If when={match(item.id)} else={actionRow(item.id)}>
          {(entry) => <BranchRow entry={entry()} selected={props.selected?.(entry()) === true} pending={selection() === item.id} />}
        </If>
      )}
      onSelect={(id) => {
        if (id === refreshItem) page.refetch();
        else if (id === moreItem) void loadMore();
        else if (id === prItem) {
          const source = props.project;
          if (source && prReference()) {
            const reference = query();
            props.close();
            openPullRequestThread(source, reference);
          }
        }
        else {
          const entry = match(id);
          const name = id === createItem ? newRef() : entry?.name;
          if (name) void selecting(id, name, entry?.remote === true);
        }
      }}
    />
  );
}

function Picker(props: { checkout: ThreadRef; anchored?: boolean; maxHeight?: number; close: () => void }) {
  const thread = () => threadOf(props.checkout.threadId, props.checkout.envId);
  const scope = () => {
    const value = thread();
    return value && isOnline(value.envId)
      ? JSON.stringify([threadKey(value), value.worktreePath])
      : null;
  };
  const enabled = () => {
    const active = thread();
    return active !== undefined && canOpenBranchPicker(active);
  };
  return (
    <RefPalette
      scope={scope()}
      revision={JSON.stringify([thread()?.branchPickerName, thread()?.gitStatus?.refsRevision])}
      load={(query, more, refresh) => loadBranchPicker(props.checkout, query, more, refresh)}
      onChoose={async (name, create) => enabled() && await choose(props.checkout, name, create)}
      locked={!enabled()}
      creatable
      project={projectOf(thread())}
      anchored={props.anchored}
      maxHeight={props.maxHeight}
      testID={props.anchored ? "branch-picker-popover" : "branch-picker-dialog"}
      close={props.close}
    />
  );
}

export function BranchPickerHost() {
  return <If when={target()?.anchor === null ? target() : null}>
    {(value) => <Picker checkout={value()} close={() => { if (target() === value()) target.set(null); }} />}
  </If>;
}

export function BranchPopover(props: { thread: ThreadView; trigger: (ref: (view: ViewRef) => void) => JSX.Element; placement: PopoverSide; fromContext?: boolean }) {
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
  const room = popoverRoom(() => active() !== null);
  const fit = () => room.fit(props.placement);
  cleanup(close);
  watch(() => [props.thread.envId, props.thread.threadId, contextTarget()] as const, ([envId, threadId, requested]) => {
    if (target()?.anchor === anchor && !active()) close();
    if (props.fromContext && requested?.envId === envId && requested.threadId === threadId) {
      contextTarget.set(null);
      open(true);
    }
  });
  return (
    <Popover open={active() !== null} placement={fit().placement} margin={popoverMargin()} onOpenChange={open} trigger={props.trigger(room.ref)}>
      <If when={active()}>
        {(checkout) => <Picker checkout={checkout()} anchored maxHeight={fit().height} close={close} />}
      </If>
    </Popover>
  );
}

export function BranchStatus(props: { thread: ThreadView; testID: string }) {
  const capsule = CapsuleControls();
  return (
    <If when={props.thread.branchPickerAvailable}>
      <BranchPopover thread={props.thread} placement="top" fromContext trigger={(ref) =>
        <View ref={ref} testID={props.testID} accessibilityLabel={t("branchPicker.switch")}
          class={contextTriggerFrame(capsule)}
          classList={{ "opacity-40": !canOpenBranchPicker(props.thread), "cursor-pointer hover:bg-surface-2": canOpenBranchPicker(props.thread) }}>
          <Icon name="branch" size={14} tone="3" />
          <Txt size="small" shrink tone="3" lines={1} middle>{props.thread.branchPickerName ?? t("envbar.detached")}</Txt>
        </View>
      } />
    </If>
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
