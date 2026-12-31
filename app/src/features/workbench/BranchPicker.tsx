import { cleanup, computed, resource, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { firstBy } from "../../lib/collections";
import { latest, task, watch } from "../../lib/reactive";
import { report } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { canWriteSourceControl, gitWorktreeOf, isOnline, projectOf, threadKey, threadOf } from "../../store/session";
import type { BranchActionView, BranchEntryView, BranchFailure, BranchPickerView, ProjectView, ThreadRef, ThreadView } from "../../store/types";
import { knownBranches, loadBranchPicker, pickBranch } from "../../store/workbench";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Popover, popoverMargin, popoverRoom, type PopoverSide } from "../../ui/Popover";
import { ContextMenu, contextTriggerFrame } from "../../ui/Menu";
import { CapsuleControls, contextFill, tag } from "../../ui/styles";
import { Spinner } from "../../ui/motion";
import { failureSlot, pressedSlot, pressing, type FailureSlot } from "../../ui/failure";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { BranchSlot } from "../composer/PlaceLabel";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { BranchItems } from "./BranchItems";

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

async function branchProblem(run: () => Promise<BranchActionView>): Promise<(() => string) | null> {
  try {
    const action = await run();
    if (!action.error) return null;
    return action.reason ? branchFailures[action.reason] : () => failureText(action.error);
  } catch {
    return () => t("failure.generic");
  }
}

export async function applyBranch(run: () => Promise<BranchActionView>, slot: FailureSlot | null = pressedSlot()): Promise<boolean> {
  const problem = await branchProblem(run);
  if (problem) report({ ok: false }, problem, slot);
  return problem === null;
}

export const switchBranch = (thread: ThreadRef, name: string) => branchProblem(() => pickBranch(thread, name, false));

const choose = (thread: ThreadRef, name: string, create: boolean) => applyBranch(() => pickBranch(thread, name, create));

function BranchRow(props: { entry: BranchEntryView; selected: boolean; pending: boolean; thread?: ThreadView; pick: () => void }) {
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
          {(label) => <View class={`shrink-0 px-1.5 ${tag}`}><Txt size="kbd" tone="3">{label()}</Txt></View>}
        </If>
        <If when={props.selected}><Icon name="check" size={14} tone="2" /></If>
      </View>}
    >
      <BranchItems name={props.entry.name} current={props.entry.current} worktree={props.entry.worktreePath} thread={props.thread}
        pick={props.thread && !props.entry.current ? { asks: false, run: props.pick } : undefined} />
    </ContextMenu>
  );
}

function ActionRow(props: { testID: string; icon?: IconName; label: string; pending?: boolean }) {
  return (
    <View class={branchRowFrame} testID={props.testID}>
      <If when={props.pending} else={
        <If when={props.icon} else={<View class="w-4 shrink-0" />}>{(name) => <Icon name={name()} size={16} tone="3" />}</If>
      }>
        <Spinner size={16} testID="branch-picker-switching" label={props.label} />
      </If>
      <Txt lines={1} shrink>{props.label}</Txt>
    </View>
  );
}

export type RefPaletteProps = {
  scope: string | null;
  revision?: string;
  known: (query: string) => BranchPickerView | undefined;
  load: (query: string, more: boolean, refresh: boolean) => Promise<BranchPickerView | null>;
  onChoose: (name: string, create: boolean, remote: boolean, entry?: BranchEntryView) => Promise<boolean>;
  locked: boolean;
  creatable: boolean;
  project?: ProjectView;
  thread?: ThreadView;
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
  const known = computed(() => key() ? props.known(query()) : undefined);
  const answer = () => !page.error() && page()?.search === search() ? page()?.value : undefined;
  const refs = () => answer() && !answer()?.error ? answer() : known();
  const selection = signal<string | null>(null);
  const refusal = failureSlot();
  const footer = () => refusal.text()
    ? <StatusLine status={errorStatus(refusal.text(), { testID: "branch-picker-refused" })} />
    : props.footer;
  const active = latest();
  cleanup(() => { active(); });
  const selecting = task(async (id: string, name: string, remote: boolean, entry?: BranchEntryView) => {
    if (!props.scope || props.locked || (id === createItem && page.loading())) return;
    const current = active();
    selection.set(id);
    try {
      if (await props.onChoose(name, id === createItem, remote, entry) && current()) props.close();
    } finally {
      if (current()) selection.set(null);
    }
  });
  const loadMore = task(async () => {
    const current = key();
    if (!current) return;
    const slot = pressedSlot();
    const next = await props.load(query(), true, false);
    if (current !== key()) return;
    if (!next || next.error) report({ ok: false, code: next?.error }, failureText, slot);
    else page.mutate({ search: search(), value: next });
  });
  const busy = () => props.locked || selecting.busy();
  const updating = () => busy() || page.loading();
  const rows = computed(() => refs()?.entries ?? []);
  const locals = computed(() => rows().filter(entry => !entry.remote));
  const remotes = computed(() => rows().filter(entry => entry.remote));
  const byId = computed(() => firstBy(rows(), refId));
  const match = (id: string) => byId().get(id);
  const newRef = () => props.creatable ? refs()?.createCandidate : undefined;
  const prReference = () => refs()?.pullRequestReference;
  const createLabel = () => t("branchPicker.create", { branch: newRef() ?? "" });
  const error = () => page.error() || answer()?.error;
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
    if (id === createItem) return <ActionRow testID="branch-picker-create" label={createLabel()} pending={selection() === createItem} />;
    if (id === moreItem) return <ActionRow testID="branch-picker-more" label={t("branchPicker.more")} pending={loadMore.busy()} />;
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
      loading={page.loading()}
      skeleton
      placeholder={t("branchPicker.search")}
      accessibilityLabel={t("branchPicker.switch")}
      empty={<Txt tone={refs()?.invalidQuery ? "warning" : "3"}>{emptyText()}</Txt>}
      footer={footer()}
      onOpenChange={(open) => { if (!open) props.close(); }}
      onQueryChange={(value) => {
        refusal.clear();
        query.set(value);
      }}
      renderItem={(item) => (
        <If when={match(item.id)} else={actionRow(item.id)}>
          {(entry) => <BranchRow entry={entry()} selected={props.selected?.(entry()) === true} pending={selection() === item.id} thread={props.thread}
            pick={() => pressing(refusal, () => void selecting(item.id, entry().name, entry().remote, entry()))} />}
        </If>
      )}
      onSelect={(id) => {
        if (id === refreshItem) page.refetch();
        else if (id === moreItem) pressing(refusal, () => void loadMore());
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
          if (name) pressing(refusal, () => void selecting(id, name, entry?.remote === true, id === createItem ? undefined : entry));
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
      known={(query) => knownBranches(props.checkout, query)}
      load={(query, more, refresh) => loadBranchPicker(props.checkout, query, more, refresh)}
      onChoose={async (name, create) => enabled() && await choose(props.checkout, name, create)}
      locked={!enabled()}
      creatable
      project={projectOf(thread())}
      thread={thread()}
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
    <Popover open={active() !== null} placement={fit().placement} size="large" picker margin={popoverMargin()} onOpenChange={open} trigger={props.trigger(room.ref)}>
      <If when={active()}>
        {(checkout) => <Picker checkout={checkout()} anchored maxHeight={fit().height} close={close} />}
      </If>
    </Popover>
  );
}

export function BranchStatus(props: { thread: ThreadView; testID: string; slotted?: boolean }) {
  const capsule = CapsuleControls();
  const branch = () => props.thread.gitStatus?.branch ?? props.thread.branch;
  const button = () => (
    <BranchPopover thread={props.thread} placement="top" fromContext trigger={(ref) =>
      <View ref={ref} testID={props.testID} accessibilityLabel={t("branchPicker.switch")}
        class={contextTriggerFrame(capsule)}
        classList={{ "opacity-40": !canOpenBranchPicker(props.thread), [contextFill]: canOpenBranchPicker(props.thread) }}>
        <Icon name={gitWorktreeOf(props.thread) ? "worktree" : "branch"} size={16} tone="3" />
        <Txt size="small" shrink tone="3" lines={1} middle>{props.thread.branchPickerName ?? t("envbar.detached")}</Txt>
      </View>
    } />
  );
  const trigger = () => (
    <ContextMenu class="min-w-0 shrink" trigger={<View>{button()}</View>}>
      <BranchItems name={untracked(branch)} current worktree={gitWorktreeOf(props.thread)} thread={props.thread}
        pick={canOpenBranchPicker(props.thread) ? { asks: true, run: () => requestAnchoredBranchPicker(props.thread) } : undefined} />
    </ContextMenu>
  );
  return (
    <If when={props.thread.branchPickerAvailable}>
      <If when={props.slotted} else={trigger()}>
        <BranchSlot>{trigger()}</BranchSlot>
      </If>
    </If>
  );
}
