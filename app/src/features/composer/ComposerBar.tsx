import { computed, effect, resource, Scroll, signal, untracked, View, type JSX, type Modifiers, type Point, type Size, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { nextFrame, pending, wait } from "../../lib/timers";
import { environmentName } from "../../shared/names";
import { machineNames } from "../../store/environments";
import { agentsIn, projectOf, threads, agentOf, environments, LOCAL } from "../../store/session";
import { launchOf } from "../../store/launches";
import { composerDrafts, MAX_MEMORY_BYTES, type AttachTarget, type Chosen } from "../../store/threads";
import type { AttachOutcome, FollowUp, ProjectView } from "../../store/types";
import { composerSearch } from "../../store/workbench";
import { Chip } from "../../ui/Chip";
import { control, corner } from "../../ui/control";
import { Frame } from "./Frame";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { CapsuleControls, composerEnd, plusPlace } from "../../ui/styles";
import { Popover } from "../../ui/Popover";
import { RichEditor, focus, type PastedFiles } from "../../ui/RichEditor";
import { composerInset, isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { modelName } from "../../store/models";
import { prefs } from "../settings/prefs";
import { type AttachmentEdit, attachToDraft, dismissRefusal, draftFocusRequested, draftReferenceOffsets, refusedAttachments, takeDraftFocus } from "../../shared/drafts";
import { openSettings } from "../../shared/dialogs";
import { failureText } from "../../shared/failures";
import { report } from "../../shared/feedback";
import { failureSlot, pressedSlot, pressing, type FailureSlot } from "../../ui/failure";
import { keyParts, ShortcutModifier, trackShortcutModifier } from "../../ui/keys";
import { alternateSendShortcuts, sendShortcuts } from "../../shared/shortcuts";
import { draftMedia, DraftAttachments } from "./Attachments";
import { composerCatalog, ThreadCatalog } from "./catalog";
import { createComposerEditor } from "./editor";
import { MentionList } from "./MentionPanel";
import { createPickerPanel, MainPickerPanel, type PickerPanel } from "./ModelPicker";
import { mainScope, ThreadScopeContext } from "../thread/scope";
import { machineSuggestions, modelSuggestions, pathSuggestion, sideCommands, sideQuestion, slashSuggestions, threadSuggestions, type BuiltinCommand, type Suggestion } from "./mentions";

function PlusButton(props: { testID: string; onReference: () => void; onPickImages?: () => void; onPickFiles?: () => void; onDelegate?: () => void }) {
  return (
    <View class={`shrink-0 bg-surface-2 ${control[28].square} ${corner.round}`}>
      <Menu
        label={t("composer.add")}
        placement="top"
        trigger={<MenuIconTrigger icon="plus" variant="round" hitSlop={isNarrow() ? 8 : 0} testID={props.testID} />}
      >
        <If when={props.onPickFiles}>{(pick) => <MenuItem label={t("composer.addFiles")} onSelect={() => pick()()} />}</If>
        <MenuItem label={t("composer.addImages")} disabled={!props.onPickImages} onSelect={() => props.onPickImages?.()} />
        <MenuItem label={t("composer.referenceFile")} onSelect={props.onReference} />
        <If when={props.onDelegate}>
          {(start) => <MenuItem label={t("composer.delegate")} testID="composer-delegate" onSelect={() => start()()} />}
        </If>
      </Menu>
    </View>
  );
}

export type SendAction = { icon: IconName; label: string };
export type DraftReferences = { offsets: ReadonlySet<number>; render: (token: string) => JSX.Element | undefined };
export type FollowUpAction = { mode: FollowUp; canSteer: boolean };

const alternateMode: Record<FollowUp, FollowUp> = { queue: "steer", steer: "queue" };
const sendLabels: Record<FollowUp | "send", () => string> = {
  send: () => t("composer.send"),
  queue: () => t("composer.queueMessage"),
  steer: () => t("composer.steerMessage"),
};

function SendButton(props: {
  stop: boolean;
  action?: SendAction;
  mode?: FollowUp;
  alternate: boolean;
  canSteer: boolean;
  disabled: boolean;
  failure: FailureSlot;
  testID: string;
  stopTestID?: string;
  onSend: () => void;
  onStop?: () => void;
}) {
  const label = () => props.action?.label ?? sendLabels[props.mode ?? "send"]();
  const shortcut = () => (props.alternate ? alternateSendShortcuts : sendShortcuts)[prefs().sendKey];
  const detail = () => {
    if (!props.canSteer || props.alternate) return undefined;
    const key = keyParts("mod").join("");
    return props.mode === "queue" ? t("composer.alternateSteer", { key }) : t("composer.alternateQueue", { key });
  };
  return (
    <View>
      <If when={props.stop} else={
        <IconButton
          icon={props.action?.icon ?? props.mode ?? "arrow-up"}
          variant="solid"
          label={label()}
          tooltip={<Tip label={label()} detail={detail()} shortcut={shortcut()} placement="top" />}
          disabled={props.disabled}
          failure={props.failure}
          onPress={props.onSend}
          testID={props.testID}
        />
      }>
        <IconButton icon="stop" variant="solid" label={t("composer.stop")} tip={{ placement: "top" }} onPress={() => props.onStop?.()} testID={props.stopTestID ?? "stop"} />
      </If>
    </View>
  );
}

const ANSWER_ROW_MIN = 560;

type PlanControl = { active: boolean; onChange: (plan: boolean) => void };

export function ComposerBar(props: {
  envId: string;
  project?: ProjectView;
  files?: boolean;
  agentId?: string;
  plan?: PlanControl;
  planID?: string;
  threadId?: string | null;
  sideCommand?: boolean;
  delegate?: boolean;
  onClear?: () => void;
  fresh?: { testID: string; onKeep: () => void };
  inputID: string;
  barID: string;
  plusID: string;
  sendID: string;
  stopID?: string;
  attachments: boolean;
  attachKey?: string | null;
  draftKey?: string;
  draft: string;
  placeholder: string;
  followUp?: FollowUpAction;
  showStop?: boolean;
  disabled: boolean;
  settingsLocked?: boolean;
  autoFocus?: boolean;
  statusLeading?: JSX.Element;
  controlsBelow?: boolean;
  controlsTestID?: string;
  roomy?: boolean;
  stacked?: boolean;
  sendAction?: SendAction;
  references?: DraftReferences;
  actions?: () => JSX.Element;
  insertion?: { id: number; text: string };
  onChange: (text: string, edit?: AttachmentEdit) => void;
  onSend: (text: string, followUp?: FollowUp) => void;
  onStop?: () => void;
  picker: (panel: PickerPanel) => JSX.Element;
}) {
  const draftTarget = () => (props.threadId && props.envId ? { envId: props.envId, threadId: props.threadId } : null);
  const wrapInset = signal<number>();
  const content = signal<Size>();
  const highlighted = signal(0);
  const bar = signal<ViewRef | null>(null);
  const width = signal(0);
  const picker = (ThreadScopeContext() === mainScope ? MainPickerPanel() : null) ?? createPickerPanel();
  const attachKey = () => (props.attachments ? props.attachKey ?? null : null);
  const media = draftMedia(() => props.attachKey);
  const refused = () => refusedAttachments(props.attachKey);
  const hasAttachments = () => media().length > 0 || refused().length > 0;
  const allowFiles = () => agentOf(props.agentId, props.envId)?.capabilities.fileAttachments === true;
  const modifier = ShortcutModifier();
  const trackModifier = (event: { modifiers: Modifiers }) => trackShortcutModifier(modifier, event);
  const canSteer = () => props.followUp?.canSteer === true;
  const alternate = () => modifier() && canSteer();
  const mode = (swap: boolean) => {
    const action = props.followUp;
    return action && swap && action.canSteer ? alternateMode[action.mode] : action?.mode;
  };
  const dragging = signal(false);
  const needsRows = () => props.roomy === true || props.stacked === true || (props.actions !== undefined && width() < ANSWER_ROW_MIN) || hasAttachments() || props.draft.includes("\n");
  const tall = () => needsRows() || wrapInset() !== undefined;
  const attachTarget = (): AttachTarget | null => {
    const key = attachKey();
    return key ? { envId: props.envId, key, allowFiles: allowFiles() } : null;
  };
  const take = (target: AttachTarget, outcomes: readonly AttachOutcome[], slot = pressedSlot()) => attachToDraft(target.key, outcomes, (ids) => {
    if (props.attachKey === target.key) editor.insertAttachments(ids);
  }, slot);
  const pasteFiles = (event: PastedFiles) => {
    const target = attachTarget();
    if (!target) return;
    const unread = event.tooLarge.map(({ name, mime, size }) => ({ file: null, name, type: mime, size }));
    take(target, [
      ...(event.files.length ? [composerDrafts.attachData(target, event.files)] : []),
      ...(event.uris.length ? [composerDrafts.attachPaths(target, event.uris)] : []),
      ...(unread.length ? [composerDrafts.attachFiles(target, unread)] : []),
    ]);
  };
  const pick = async (choose: () => Promise<Chosen>) => {
    const target = attachTarget();
    if (!target) return;
    const moved = launchOf(target.key)?.draftKey;
    const slot = pressedSlot();
    const chosen = await choose().catch(() => null);
    if (!chosen) return report({ ok: false }, failureText, slot);
    const key = moved ? moved() : target.key;
    if (!key) return;
    const destination = { ...target, key };
    take(destination, composerDrafts.attachChosen(destination, chosen), slot);
  };
  const dropFiles = (event: Chosen) => {
    dragging.set(false);
    const target = attachTarget();
    if (!target) return;
    take(target, composerDrafts.attachChosen(target, event));
  };
  const shared = ThreadCatalog();
  const local = composerCatalog(() => shared && props.threadId ? undefined : props);
  const source = () => shared && props.threadId ? shared : local;
  const catalog = () => source().view();
  const refusedSend = failureSlot();
  const editor = createComposerEditor({
    envId: () => props.envId,
    modelLabel: (id, model) => modelName(agentOf(id, props.envId), model),
    contextOffsets: (text) => props.references?.offsets ?? draftReferenceOffsets(props.draftKey ?? draftTarget(), text),
    renderReference: (token) => props.references?.render(token),
    media,
    onChange: (text, edit) => {
      refusedSend.clear();
      props.onChange(text, props.attachKey ? edit : undefined);
      highlighted.set(0);
    },
    onSend: (swap) => submit(swap),
  });
  effect(() => editor.load(props.draft, source().invocations()));
  const resetWrap = () => wrapInset.set(undefined);
  watch(() => props.draft ? content() : undefined, (size) => {
    if (size && size.height > 32 && !tall()) wrapInset.set(width() - size.width);
  });
  watch(computed(() => props.plan?.active), resetWrap);
  watch(computed(() => props.attachments), resetWrap);
  const reflow = pending();
  const checkCompactFit = () => {
    if (wrapInset() === undefined) return;
    if (needsRows() || !props.draft) return resetWrap();
    reflow.frame(() => {
      const inset = wrapInset();
      const session = editor.session;
      if (inset === undefined || session.composing) return;
      const first = session.coordsAtPos(1) as Point | null;
      const last = session.coordsAtPos(session.characters("nodeSize") - 3) as Point | null;
      if (first && last && last.y === first.y && Math.abs(last.x - first.x) <= width() - inset) resetWrap();
    });
  };
  watch(width, checkCompactFit);
  editor.session.on("revision", checkCompactFit);
  effect(() => editor.setSendKey(prefs().sendKey, canSteer()));
  const summoned = untracked(() => !props.draftKey && draftFocusRequested(draftTarget()));
  effect(() => {
    const target = draftTarget();
    if (props.draftKey || !target || !draftFocusRequested(target)) return;
    nextFrame(() => {
      if (takeDraftFocus(target)) editor.session.run(focus("end"));
    });
  });
  watch(
    () => props.insertion,
    (insertion) => {
      if (!insertion) return;
      editor.session.insertContent(insertion.text);
      editor.session.focus();
    },
  );
  const trigger = computed(() => editor.mention()?.open ? editor.mention()?.key : undefined);
  const delegating = signal(false);
  const targets = () => agentsIn(props.envId).filter((agent) => agent.enabled && agent.available);
  const canDelegate = () => props.delegate && catalog()?.canDelegate && agentOf(props.agentId, props.envId)?.available
    && modelSuggestions(targets(), "").length > 0;
  watch(trigger, (key) => { if (key !== "mention") delegating.set(false); });
  const startDelegation = () => {
    if (!canDelegate()) return;
    editor.session.run(focus("end"));
    delegating.set(true);
    editor.startMention(t("composer.delegateDraft"));
  };
  const query = computed(() => editor.mention()?.query ?? "");
  const pathRequest = computed(() =>
    trigger() === "mention" && !delegating() ? { needle: query(), project: props.project, threadId: props.threadId ?? null } : null,
  );
  const pathSearch = resource(pathRequest, async (request, info) => {
    await wait(100);
    if (info.signal.aborted || !request.project || props.files === false) return { request, paths: [] };
    const result = await composerSearch(request.project, request.threadId, request.needle).catch(() => null);
    const hits = result?.entries.filter((hit) => hit.kind === "file") ?? [];
    return { request, paths: hits.map((hit) => pathSuggestion(hit.path)) };
  });
  const searchedPaths = () => {
    const done = pathSearch();
    return done && done.request === pathRequest() ? done.paths : undefined;
  };
  const names = resource(() => trigger() === "mention" && !delegating() && props.envId, machineNames);
  const linked = computed(() => new Map(names.loading() ? [] : names()?.links.map((item) => [item.envId, item.label])));
  const machines = () => {
    const catalog = names();
    if (names.loading() || !catalog?.supported) return [];
    return environments().flatMap((item) => {
      const envId = item.envId === LOCAL ? catalog.localId : item.envId;
      return envId && item.envId !== props.envId ? [{ envId, label: environmentName(item) }] : [];
    });
  };
  const suggestions = computed((): Suggestion[] => {
    const active = editor.mention();
    if (!active?.open) return [];
    if (active.key === "mention" && delegating()) return modelSuggestions(targets(), active.query);
    if (active.key === "slash") {
      const builtins: BuiltinCommand[] = props.settingsLocked ? [] : [{ name: "model", detail: t("composer.cmd.model"), token: "", run: () => picker.set({}) }];
      if (props.plan && !props.settingsLocked) {
        builtins.push(props.plan.active
          ? { name: "default", detail: t("composer.cmd.default"), token: "", atStartOnly: true, run: () => props.plan?.onChange(false) }
          : { name: "plan", detail: t("composer.cmd.plan"), token: "", atStartOnly: true, run: () => props.plan?.onChange(true) });
      }
      if (props.onClear) builtins.push({ name: "clear", detail: t("composer.cmd.clear"), token: "", atStartOnly: true, run: () => props.onClear?.() });
      if (props.threadId && agentOf(props.agentId, props.envId)?.capabilities.compact) {
        builtins.push({ name: "compact", detail: t("composer.cmd.compact"), token: "/compact", atStartOnly: true });
      }
      if (props.sideCommand) {
        for (const token of sideCommands) {
          builtins.push({ name: token.slice(1), detail: t("composer.cmd.side"), token, atStartOnly: true });
        }
      }
      builtins.push({ name: "settings", detail: t("composer.cmd.settings"), token: "", atStartOnly: true, run: () => openSettings() });
      const found = catalog();
      return slashSuggestions({
        query: active.query,
        atStart: active.range.from === 1,
        builtins,
        commands: found?.commands ?? [],
        skills: found?.skills ?? [],
      });
    }
    return [
      ...threadSuggestions(threads(), props.envId, active.query, (thread) => projectOf(thread)?.name, props.threadId ?? undefined, linked(), names()?.localId),
      ...machineSuggestions(machines(), linked(), active.query, (known) => known ? t("peer.batchLinked") : t("peer.askToLink")),
      ...modelSuggestions(agentsIn(props.envId), active.query),
      ...(searchedPaths() ?? []),
    ];
  });
  const choose = (entry: Suggestion) => {
    editor.choose(entry);
    highlighted.set(0);
    if (entry.kind === "command") {
      if (props.sideCommand && sideQuestion(entry.token) === "" && sideQuestion(editor.text()) === "") {
        props.onSend(editor.text());
      } else entry.run?.();
    }
  };
  const listOpen = () => suggestions().length > 0;
  const submit = (swap = false) => {
    if (editor.session.composing) return;
    const entry = suggestions()[highlighted()];
    if (entry) choose(entry);
    else if (!props.disabled) pressing(refusedSend, () => props.onSend(editor.text(), mode(swap)));
  };
  watch(searchedPaths, (found) => {
    if (found && !names.loading() && !suggestions().length) editor.closeList();
  });
  effect(() => {
    if (trigger() === "slash" && !source().loading() && !suggestions().length) editor.closeList();
  });
  watch(editor.captured, ({ key, count }) => {
    if (!count) return;
    const entries = suggestions();
    if (!entries.length) {
      if (key === "Enter" && prefs().sendKey === "enter") submit();
      return;
    }
    if (key === "ArrowUp" || key === "ArrowDown") {
      const step = key === "ArrowDown" ? 1 : -1;
      highlighted.set((highlighted() + step + entries.length) % entries.length);
    } else if (key === "Tab" || key === "Enter") {
      const entry = entries[highlighted()];
      if (entry) choose(entry);
    }
  });
  return (
    <CapsuleControls.Provider value={true}>
      <View
        ref={(view) => bar.set(view)}
        class={`relative w-full ${corner.composer}`}
        classList={{ "ring-2 ring-focus/50": dragging() && attachKey() !== null }}
        onLayout={({ bounds }) => width.set(bounds.size.width)}
        onKeyDown={trackModifier}
        onKeyUp={trackModifier}
        onTouchStart={trackModifier}
        onFileDragEnter={() => dragging.set(attachKey() !== null)}
        onFileDragLeave={() => dragging.set(false)}
        onFileDrop={dropFiles}
      >
        <Popover open={listOpen()} placement="top" anchor={bar()} onOpenChange={(open) => { if (!open) editor.closeList(); }}>
          <MentionList width={width()} suggestions={suggestions()} highlighted={highlighted()} onChoose={choose} />
        </Popover>
        <Frame kind={tall() ? "composer-stacked" : "composer"} testID={props.barID}>
          <DraftAttachments envId={props.envId} items={media()} refused={refused()} onRemove={editor.removeAttachment}
            onDismiss={(id) => { if (props.attachKey) dismissRefusal(props.attachKey, id); }} testID={`${props.barID}-attachments`} />
          <Scroll
            bounces={false}
            scrollbar={false}
            class="min-w-0"
            classList={{ "flex-1": !tall(), "mb-2 w-full pr-1": tall() }}
            style={tall() ? undefined : { marginLeft: props.attachments ? 28 : 0 }}
          >
            <RichEditor
              editor={editor.session}
              testID={props.inputID}
              placeholder={props.placeholder}
              autoFocus={props.autoFocus || summoned}
              hasAttachmentButton={props.attachments === true}
              pasteMaxSize={MAX_MEMORY_BYTES}
              onPasteFiles={attachKey() ? pasteFiles : undefined}
              stacked={tall()}
              roomy={props.roomy}
              onContentSizeChange={({ contentSize }) => content.set(contentSize)}
            />
          </Scroll>
          <If when={props.attachments}>
            <View class={plusPlace}>
              <PlusButton
                testID={props.plusID}
                onDelegate={canDelegate() ? startDelegation : undefined}
                onReference={() => editor.startMention()}
                onPickFiles={attachKey() && allowFiles() ? () => void pick(composerDrafts.pickFiles) : undefined}
                onPickImages={attachKey() ? () => void pick(composerDrafts.pickImages) : undefined}
              />
            </View>
          </If>
          <View
            class="min-h-7 min-w-0 shrink-0 flex-row items-center justify-end gap-1"
            classList={{
              "max-w-[35%]": !tall(),
              [`max-w-full self-end ${composerEnd}`]: tall(),
              "pl-11": tall() && props.attachments === true,
              "pl-2": tall() && props.attachments !== true,
            }}
          >
            <If when={props.fresh}>
              {(fresh) => (
                <Chip
                  testID={fresh().testID}
                  label={t("composer.fresh")}
                  accessibilityLabel={t("composer.fresh.keep")}
                  trailingIcon="close"
                  tooltip={<Tip label={t("composer.fresh.title")} detail={t("composer.fresh.detail")} placement="top" />}
                  onPress={fresh().onKeep}
                />
              )}
            </If>
            <If when={props.plan?.active}>
              <Chip
                testID={props.planID ?? "plan-mode"}
                disabled={props.settingsLocked}
                label={t("composer.planMode")}
                accessibilityLabel={t("composer.cmd.default")}
                trailingIcon="close"
                tooltip={<Tip label={t("composer.cmd.default")} placement="top" />}
                onPress={() => props.plan?.onChange(false)}
              />
            </If>
            <If when={!props.controlsBelow}>
              <View class="min-w-0 shrink">
                {props.picker(picker)}
              </View>
            </If>
            <If when={props.actions} else={
              <SendButton
                stop={props.showStop === true}
                action={props.sendAction}
                mode={mode(alternate())}
                canSteer={canSteer()}
                alternate={alternate()}
                disabled={props.disabled}
                failure={refusedSend}
                testID={props.sendID}
                stopTestID={props.stopID}
                onSend={() => submit(alternate())}
                onStop={props.onStop}
              />
            }>
              {(actions) => actions()()}
            </If>
          </View>
        </Frame>
        <If when={props.controlsBelow}>
          <View testID={props.controlsTestID} class="mt-1 h-6 w-full flex-row items-center justify-end gap-1" style={{ paddingLeft: composerInset + 2, paddingRight: composerInset }}>
            <View class="min-w-0 flex-1 flex-row items-center gap-1">
              {props.statusLeading}
            </View>
            <View class="min-w-0 shrink">
              {props.picker(picker)}
            </View>
          </View>
        </If>
      </View>
    </CapsuleControls.Provider>
  );
}
