import { computed, effect, resource, Scroll, signal, untracked, View, type JSX, type Modifiers, type Point, type Size, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { lingering, watch } from "../../lib/reactive";
import { nextFrame, pending, wait } from "../../lib/timers";
import { machineName } from "../../shared/names";
import { machineNames } from "../../store/environments";
import { agentsIn, projectOf, threads, agentOf, environments, LOCAL } from "../../store/session";
import { launchOf } from "../../store/launches";
import { composerDrafts, MAX_MEMORY_BYTES, type AttachTarget, type Chosen } from "../../store/threads";
import type { AttachOutcome, FollowUp, ProjectView, ThreadView } from "../../store/types";
import { workstreamBook } from "../../store/workstreams";
import { composerSearch } from "../../store/workbench";
import { Chip } from "../../ui/Chip";
import { control, corner } from "../../ui/control";
import { Frame, type FrameKind } from "./Frame";
import { Icon } from "../../ui/Icon";
import { IconButton, MicroButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { foldMs, FoldInto } from "../../ui/motion";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { CapsuleControls, composerEnd, plusPlace, replyInset } from "../../ui/styles";
import { Popover } from "../../ui/Popover";
import { RichEditor, focus, type PastedFiles } from "../../ui/RichEditor";
import { composerInset, isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { modelName } from "../../store/models";
import { prefs } from "../settings/prefs";
import { type AttachmentEdit, attachToDraft, dismissRefusal, draftFocusRequested, draftReferenceOffsets, refusedAttachments, takeDraftFocus, threadDraftKey } from "../../shared/drafts";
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
import { createPickerPanel, MainPickerPanel, SidePickerPanel, type PickerPanel } from "./ModelPicker";
import { mainScope, ThreadScopeContext } from "../thread/scope";
import { machineSuggestions, modelSuggestions, pathMayMatch, pathSuggestion, sideCommands, sideQuestion, slashSuggestions, threadSuggestions, type BuiltinCommand, type ProjectPart, type Suggestion } from "./mentions";
import { partSuggestions, projectMentions, projectParts, type ProjectMenu } from "./projectMenu";

function PlusButton(props: { testID: string; onReference: () => void; onPickImages?: () => void; onPickFiles?: () => void; onDelegate?: () => void }) {
  return (
    <View class={`shrink-0 bg-surface-2 ${control[28].square} ${corner.round}`}>
      <Menu
        label={t("composer.add")}
        placement="top"
        trigger={<MenuIconTrigger icon="plus" variant="round" hitSlop={isNarrow() ? 8 : 0} testID={props.testID} />}
      >
        <If when={props.onPickFiles}>{(pick) => <MenuItem icon="file" label={t("composer.addFiles")} asks onSelect={() => pick()()} />}</If>
        <MenuItem icon="image" label={t("composer.addImages")} asks disabled={!props.onPickImages} onSelect={() => props.onPickImages?.()} />
        <MenuItem icon="mention" label={t("composer.referenceFile")} onSelect={props.onReference} />
        <If when={props.onDelegate}>
          {(start) => <MenuItem icon="subagents" label={t("composer.delegate")} asks testID="composer-delegate" onSelect={() => start()()} />}
        </If>
      </Menu>
    </View>
  );
}

function MenuButton(props: { testID: string; closing: () => boolean; onPress: () => void }) {
  let shown = false;
  return <IconButton icon="plus" variant="soft" label={t("composer.add")} tip={{ placement: "top" }} opensPopup testID={props.testID}
    onPressDown={() => { shown = props.closing(); }} onPress={() => { if (!shown) props.onPress(); }} />;
}

export type SendAction = { icon: IconName; label: string; alternate?: { label: string; detail: (key: string) => string } };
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
  const label = () => (props.alternate ? props.action?.alternate?.label : undefined) ?? props.action?.label ?? sendLabels[props.mode ?? "send"]();
  const shortcut = () => (props.alternate ? alternateSendShortcuts : sendShortcuts)[prefs().sendKey];
  const detail = () => {
    if (!props.canSteer || props.alternate) return undefined;
    const key = keyParts("mod").join("");
    if (props.action?.alternate) return props.action.alternate.detail(key);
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
export type ReplyTarget = { testID: string; label: string; icon?: IconName; removeLabel?: string; onRemove: () => void };

function ReplyBar(props: { reply: ReplyTarget; stacked: boolean }) {
  return (
    <View testID={props.reply.testID} class="w-full min-w-0 flex-row items-center gap-2 pb-1.5" classList={{ [replyInset.stacked]: props.stacked, [replyInset.line]: !props.stacked }}>
      <Icon name={props.reply.icon ?? "reply"} size={14} tone="3" />
      <Txt size="small" tone="2" lines={1} grow>{props.reply.label}</Txt>
      <MicroButton icon="close" round label={props.reply.removeLabel ?? t("workstream.ask.stopReplying")} tip={{ placement: "top" }} onPress={props.reply.onRemove} testID={`${props.reply.testID}-remove`} />
    </View>
  );
}

export function ComposerBar(props: {
  envId: string;
  project?: ProjectView;
  lead?: ThreadView;
  files?: boolean;
  agentId?: string;
  plan?: PlanControl;
  planID?: string;
  threadId?: string | null;
  filesFrom?: string;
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
  focusOn?: number;
  statusLeading?: JSX.Element;
  controlsBelow?: boolean;
  controlsTestID?: string;
  roomy?: boolean;
  stacked?: boolean;
  sendAction?: SendAction;
  references?: DraftReferences;
  actions?: () => JSX.Element;
  reply?: ReplyTarget;
  onFocusChange?: (focused: boolean) => void;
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
  const picker = (ThreadScopeContext() === mainScope ? MainPickerPanel() : SidePickerPanel()) ?? createPickerPanel();
  const plus = () => props.attachments || props.lead !== undefined;
  const attachKey = () => (props.attachments ? props.attachKey ?? null : null);
  const media = draftMedia(() => props.attachKey);
  const refused = () => refusedAttachments(props.attachKey);
  const hasAttachments = () => media().length > 0 || refused().length > 0;
  const allowFiles = () => agentOf(props.agentId, props.envId)?.capabilities.fileAttachments === true;
  const modifier = ShortcutModifier();
  const trackModifier = (event: { modifiers: Modifiers }) => trackShortcutModifier(modifier, event);
  const canSteer = () => props.followUp?.canSteer === true || props.sendAction?.alternate !== undefined;
  const alternate = () => modifier() && canSteer();
  const mode = (swap: boolean) => {
    if (props.sendAction?.alternate) return swap ? "steer" : undefined;
    const action = props.followUp;
    return action && swap && action.canSteer ? alternateMode[action.mode] : action?.mode;
  };
  const dragging = signal(false);
  const needsRows = () => props.roomy === true || props.stacked === true || (props.actions !== undefined && width() < ANSWER_ROW_MIN) || hasAttachments() || props.draft.includes("\n");
  const tall = () => needsRows() || wrapInset() !== undefined;
  const reply = lingering(() => props.reply, foldMs);
  const frame = (): FrameKind => {
    if (tall()) return "composer-stacked";
    return reply() ? "composer-replying" : "composer";
  };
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
    draftKey: () => props.draftKey ?? props.attachKey ?? threadDraftKey(draftTarget()),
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
  editor.session.on("focus", () => props.onFocusChange?.(true));
  editor.session.on("blur", () => props.onFocusChange?.(false));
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
  const summoned = untracked(() => draftFocusRequested(props.draftKey ?? draftTarget()));
  effect(() => {
    const target = props.draftKey ?? draftTarget();
    if (!target || !draftFocusRequested(target) || !content()) return;
    nextFrame(() => {
      if (takeDraftFocus(target)) editor.session.run(focus("end"));
    });
  });
  watch(() => props.focusOn, () => void editor.session.run(focus("end")));
  watch(
    () => props.insertion,
    (insertion) => {
      if (!insertion) return;
      editor.session.insertContent(insertion.text);
      editor.session.focus();
    },
  );
  const trigger = computed(() => editor.mention()?.open ? editor.mention()?.key : undefined);
  const narrowed = signal<"model" | ProjectPart | null>(null);
  const summonedMenu = signal(false);
  const book = workstreamBook(() => props.lead);
  const menu = (): ProjectMenu | undefined => props.lead && { project: props.lead, book: book() };
  const targets = () => agentsIn(props.envId).filter((agent) => agent.enabled && agent.available);
  const canDelegate = () => props.delegate && catalog()?.canDelegate && agentOf(props.agentId, props.envId)?.available
    && modelSuggestions(targets(), "").length > 0;
  watch(trigger, (key) => {
    if (key !== "mention") narrowed.set(null);
    if (key !== "slash") summonedMenu.set(false);
  });
  const startDelegation = () => {
    if (!canDelegate()) return;
    editor.session.run(focus("end"));
    narrowed.set("model");
    editor.startMention(t("composer.delegateDraft"));
  };
  const query = computed(() => editor.mention()?.query ?? "");
  const openMenu = () => {
    editor.session.run(focus("end"));
    editor.startMenu();
    summonedMenu.set(true);
  };
  let closing = false;
  const dismiss = () => {
    closing = true;
    nextFrame(() => { closing = false; });
    const bare = untracked(() => (summonedMenu() || (menu() !== undefined && narrowed() !== null)) && query() === "");
    if (bare) editor.clearQuery();
    else editor.closeList();
  };
  const pathRequest = computed(() =>
    trigger() === "mention" && narrowed() === null ? { needle: query(), project: props.project, threadId: props.threadId ?? props.filesFrom ?? null } : null,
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
  const shownPaths = computed(() => {
    const now = pathRequest();
    const done = pathSearch();
    if (!now || !done || done.request.project !== now.project || done.request.threadId !== now.threadId) return [];
    return done.request === now ? done.paths : done.paths.filter((entry) => pathMayMatch(now.needle, entry.detail));
  });
  const names = resource(() => trigger() === "mention" && narrowed() === null && props.envId, async (envId) => ({ envId, catalog: await machineNames(envId) }));
  const named = () => {
    const read = names();
    return read?.envId === props.envId ? read.catalog : undefined;
  };
  const linked = computed(() => new Map(named()?.links.map((item) => [item.envId, item.label])));
  const machines = () => {
    const catalog = named();
    if (!catalog?.supported) return [];
    return environments().flatMap((item) => {
      const envId = item.envId === LOCAL ? catalog.localId : item.envId;
      return envId && item.envId !== props.envId ? [{ envId, label: machineName(item), advertisedLabel: item.advertisedLabel }] : [];
    });
  };
  const attachRows = (needle: string): Suggestion[] => {
    if (!attachKey()) return [];
    const rows = [
      ...(allowFiles() ? [{ images: false, label: t("composer.addFiles"), pick: composerDrafts.pickFiles }] : []),
      { images: true, label: t("composer.addImages"), pick: composerDrafts.pickImages },
    ];
    return rows.filter(({ label }) => label.toLowerCase().includes(needle.trim().toLowerCase()))
      .map(({ images, label, pick: choose }) => ({ kind: "attach", key: images ? "attach:images" : "attach:files", label, detail: "", token: "", images, run: () => void pick(choose) }));
  };
  const suggestions = computed((): Suggestion[] => {
    const active = editor.mention();
    if (!active?.open) return [];
    const within = narrowed();
    const project = menu();
    if (active.key === "mention" && within === "model") return modelSuggestions(targets(), active.query);
    if (active.key === "mention" && within && within !== "model" && project) return partSuggestions(project, within, active.query);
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
        for (const token of project && !active.query ? sideCommands.slice(0, 1) : sideCommands) {
          builtins.push({ name: token.slice(1), detail: t("composer.cmd.side"), token, atStartOnly: true });
        }
      }
      builtins.push({ name: "settings", detail: t("composer.cmd.settings"), token: "", atStartOnly: true, run: () => openSettings() });
      const found = catalog();
      const usual = slashSuggestions({
        query: active.query,
        atStart: active.range.from === 1,
        builtins,
        commands: found?.commands ?? [],
        skills: found?.skills ?? [],
      });
      if (!project) return usual;
      return [...projectParts(active.query), ...attachRows(active.query), ...usual, ...(active.query.trim() ? projectMentions(project, active.query) : [])];
    }
    const kept = project ? projectMentions(project, active.query) : [];
    return [
      ...kept,
      ...threadSuggestions(project ? threads().filter((thread) => thread.parentThreadId !== project.project.threadId) : threads(), props.envId, active.query, (thread) => projectOf(thread)?.name, props.threadId ?? undefined, linked(), named()?.localId),
      ...machineSuggestions(machines(), linked(), active.query, (known) => known ? t("peer.batchLinked") : t("peer.askToLink")),
      ...modelSuggestions(agentsIn(props.envId), active.query),
      ...shownPaths(),
    ];
  });
  const awaited = computed((): "command" | "file" | undefined => {
    if (!editor.mention()?.open || narrowed() !== null) return undefined;
    if (trigger() === "slash") return source().loading() && !catalog() ? "command" : undefined;
    const searches = props.project !== undefined && props.files !== false;
    return searches && !searchedPaths() && shownPaths().length === 0 ? "file" : undefined;
  });
  const choose = (entry: Suggestion) => {
    summonedMenu.set(false);
    if (entry.kind === "part") {
      editor.narrow();
      narrowed.set(entry.part);
      highlighted.set(0);
      return;
    }
    if (entry.kind === "item") {
      const key = props.draftKey ?? threadDraftKey(draftTarget());
      const token = key && composerDrafts.addContext(key, entry.record);
      if (token) editor.choose({ ...entry, token });
      else report({ ok: false });
      highlighted.set(0);
      return;
    }
    editor.choose(entry);
    highlighted.set(0);
    if (entry.kind === "attach") entry.run();
    if (entry.kind === "command") {
      if (props.sideCommand && sideQuestion(entry.token) === "" && sideQuestion(editor.text()) === "") {
        props.onSend(editor.text());
      } else entry.run?.();
    }
  };
  const listOpen = () => suggestions().length > 0 || awaited() !== undefined;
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
        <Popover open={listOpen()} placement="top" anchor={bar()} onOpenChange={(open) => { if (!open) dismiss(); }}>
          <MentionList width={width()} tall={props.lead !== undefined} suggestions={suggestions()} awaited={awaited()} highlighted={highlighted()} onHighlight={highlighted.set} onChoose={choose} />
        </Popover>
        <Frame kind={frame()} testID={props.barID}>
          <If when={reply()}>
            {(target) => <FoldInto folded={!props.reply} arrivesFrom={0} room="w-full"><ReplyBar reply={target()} stacked={tall()} /></FoldInto>}
          </If>
          <DraftAttachments envId={props.envId} items={media()} refused={refused()} onRemove={editor.removeAttachment}
            onDismiss={(id) => { if (props.attachKey) dismissRefusal(props.attachKey, id); }} testID={`${props.barID}-attachments`} />
          <Scroll
            bounces={false}
            scrollbar={false}
            class="min-w-0"
            classList={{ "flex-1": !tall(), "mb-2 w-full": tall() }}
            style={tall() ? undefined : { marginLeft: plus() ? 28 : 0 }}
          >
            <RichEditor
              editor={editor.session}
              testID={props.inputID}
              placeholder={props.placeholder}
              autoFocus={props.autoFocus || summoned}
              hasAttachmentButton={plus()}
              pasteMaxSize={MAX_MEMORY_BYTES}
              onPasteFiles={attachKey() ? pasteFiles : undefined}
              stacked={tall()}
              roomy={props.roomy}
              onContentSizeChange={({ contentSize }) => content.set(contentSize)}
            />
          </Scroll>
          <If when={plus()}>
            <View class={plusPlace}>
              <If when={!props.lead} else={<MenuButton testID={props.plusID} closing={() => closing} onPress={openMenu} />}>
                <PlusButton
                  testID={props.plusID}
                  onDelegate={canDelegate() ? startDelegation : undefined}
                  onReference={() => editor.startMention()}
                  onPickFiles={attachKey() && allowFiles() ? () => void pick(composerDrafts.pickFiles) : undefined}
                  onPickImages={attachKey() ? () => void pick(composerDrafts.pickImages) : undefined}
                />
              </If>
            </View>
          </If>
          <View
            class="min-h-7 min-w-0 shrink-0 flex-row items-center justify-end gap-1"
            classList={{
              "max-w-[35%]": !tall(),
              [`max-w-full self-end ${composerEnd}`]: tall(),
              "pl-11": tall() && plus(),
              "pl-2": tall() && !plus(),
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
