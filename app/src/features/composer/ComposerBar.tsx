import { computed, effect, resource, signal, View, type Bounds, type JSX, type Modifiers, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Swap } from "../../ui/motion";
import { watch } from "../../lib/reactive";
import { nextFrame, wait } from "../../lib/timers";
import { agentsIn, isOnline, projectOf, threads, agentOf } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { AttachOutcome, FollowUp, AttachmentInput, ProjectView } from "../../store/types";
import { composerSearch, workspaceCatalog } from "../../store/workbench";
import { Chip } from "../../ui/Chip";
import { Frame } from "./Frame";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { CapsuleControls } from "../../ui/styles";
import { Popover } from "../../ui/Popover";
import { RichEditor, focus, insertContent, type PastedFiles } from "../../ui/RichEditor";
import { composerInset, isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { modelName } from "../../store/models";
import { prefs } from "../settings/prefs";
import { type AttachmentEdit, attachToDraft, draftFocusRequested, draftReferenceOffsets, takeDraftFocus } from "../../shared/drafts";
import { openSettings } from "../../shared/dialogs";
import { keyParts, ShortcutModifier, trackShortcutModifier } from "../../ui/keys";
import { alternateSendShortcuts, sendShortcuts } from "../../shared/shortcuts";
import { draftMedia, DraftAttachments } from "./Attachments";
import { createComposerEditor } from "./editor";
import { MentionList } from "./MentionPanel";
import { createPickerPanel, MainPickerPanel, type PickerPanel } from "./ModelPicker";
import { mainScope, ThreadScopeContext } from "../thread/scope";
import { modelSuggestions, pathSuggestion, slashSuggestions, threadSuggestions, type BuiltinCommand, type Suggestion } from "./mentions";

const MAX_UPLOAD_BYTES = 10 * 1024 * 1024;

type DroppedFile = { file: File | null; name: string; type: string; size: number; status: "read" | "tooLarge" };

async function readFiles(files: DroppedFile[]): Promise<{ inputs: AttachmentInput[]; tooLarge: string[] }> {
  const inputs: AttachmentInput[] = [];
  const tooLarge: string[] = [];
  for (const entry of files) {
    if (entry.status === "tooLarge" || entry.size > MAX_UPLOAD_BYTES || !entry.file) tooLarge.push(entry.name);
    else inputs.push({ name: entry.name, mime: entry.type, data: new Uint8Array(await entry.file.arrayBuffer()) });
  }
  return { inputs, tooLarge };
}

function tooLargeOutcome(names: string[]): AttachOutcome {
  return { added: [], rejected: names.map((name) => ({ name, reason: "tooLarge" as const })), code: null };
}

function PlusButton(props: { testID: string; onReference: () => void; onPickImages?: () => void; onPickFiles?: () => void; onDelegate?: () => void }) {
  return (
    <View class="size-6 shrink-0">
      <Menu
        label={t("composer.add")}
        placement="top"
        trigger={<MenuIconTrigger icon="plus" size={24} iconSize={14} variant="round" hitSlop={isNarrow() ? 10 : 0} testID={props.testID} />}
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

type FollowUpAction = { mode: FollowUp; canSteer: boolean };

const alternateMode: Record<FollowUp, FollowUp> = { queue: "steer", steer: "queue" };
const sendLabels: Record<FollowUp | "send", () => string> = {
  send: () => t("composer.send"),
  queue: () => t("composer.queueMessage"),
  steer: () => t("composer.steerMessage"),
};

function SendButton(props: {
  stop: boolean;
  mode?: FollowUp;
  alternate: boolean;
  canSteer: boolean;
  disabled: boolean;
  testID: string;
  stopTestID?: string;
  identity?: unknown;
  onSend: () => void;
  onStop?: () => void;
}) {
  const label = () => sendLabels[props.mode ?? "send"]();
  const shortcut = () => (props.alternate ? alternateSendShortcuts : sendShortcuts)[prefs().sendKey];
  const detail = () => {
    if (!props.canSteer || props.alternate) return undefined;
    const key = keyParts("mod").join("");
    return props.mode === "queue" ? t("composer.alternateSteer", { key }) : t("composer.alternateQueue", { key });
  };
  return (
    <Swap value={props.stop} identity={props.identity}>
      <If when={props.stop} else={
        <IconButton
          icon={props.mode ?? "arrow-up"}
          variant="solid"
          size={24}
          iconSize={14}
          label={label()}
          tooltip={<Tip label={label()} detail={detail()} shortcut={shortcut()} placement="top" />}
          disabled={props.disabled}
          onPress={props.onSend}
          testID={props.testID}
        />
      }>
        <IconButton icon="stop" variant="solid" size={24} iconSize={14} label={t("composer.stop")} tip={{ placement: "top" }} onPress={() => props.onStop?.()} testID={props.stopTestID ?? "stop"} />
      </If>
    </Swap>
  );
}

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
  inputID: string;
  barID: string;
  plusID: string;
  sendID: string;
  stopID?: string;
  attachments: boolean;
  attachKey?: string | null;
  draft: string;
  placeholder: string;
  followUp?: FollowUpAction;
  showStop?: boolean;
  disabled: boolean;
  autoFocus?: boolean;
  statusLeading?: JSX.Element;
  controlsBelow?: boolean;
  controlsID?: string;
  roomy?: boolean;
  actions?: () => JSX.Element;
  insertion?: { id: number; text: string };
  onChange: (text: string, edit?: AttachmentEdit) => void;
  onSend: (text: string, followUp?: FollowUp) => void;
  onStop?: () => void;
  picker: (panel: PickerPanel) => JSX.Element;
}) {
  const draftTarget = () => (props.threadId && props.envId ? { envId: props.envId, threadId: props.threadId } : null);
  const stacked = signal(false);
  const highlighted = signal(0);
  const bar = signal<ViewRef | null>(null);
  const barBounds = signal<Bounds | null>(null);
  const width = () => barBounds()?.size.width ?? 0;
  const picker = (ThreadScopeContext() === mainScope ? MainPickerPanel() : null) ?? createPickerPanel();
  const attachKey = () => (props.attachments ? props.attachKey ?? null : null);
  const media = draftMedia(() => props.attachKey);
  const hasAttachments = () => media().length > 0;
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
  const tall = () => props.roomy === true || props.actions !== undefined || stacked() || hasAttachments();
  const intake = (attach: (envId: string, key: string, files: boolean) => Promise<AttachOutcome>) => {
    const key = attachKey();
    if (!key) return;
    const insert = editor.captureInsertion();
    void attachToDraft(() => attach(props.envId, key, allowFiles()), (ids) => {
      if (props.attachKey === key) insert(ids);
    });
  };
  const pasteFiles = (event: PastedFiles) => {
    if (event.files.length) intake((envId, key, files) => composerDrafts.attachBytes(envId, key, event.files, files));
    if (event.uris.length) intake((envId, key, files) => composerDrafts.attachFiles(envId, key, event.uris, files));
    if (event.tooLarge.length) intake(async () => tooLargeOutcome(event.tooLarge.map((file) => file.name)));
  };
  const attachFiles = (load: () => Promise<DroppedFile[]>) => {
    intake(async (envId, key, files) => {
      const { inputs, tooLarge } = await readFiles(await load());
      const outcome = await composerDrafts.attachBytes(envId, key, inputs, files);
      return { ...outcome, rejected: [...outcome.rejected, ...tooLargeOutcome(tooLarge).rejected] };
    });
  };
  const dropFiles = (event: { uris: string[]; files: DroppedFile[] }) => {
    dragging.set(false);
    if (event.uris.length) intake((envId, key, files) => composerDrafts.attachFiles(envId, key, event.uris, files));
    if (event.files.length) attachFiles(async () => event.files);
  };
  const editor = createComposerEditor({
    envId: () => props.envId,
    modelLabel: (id, model) => modelName(agentOf(id, props.envId), model),
    contextOffsets: (text) => draftReferenceOffsets(draftTarget(), text),
    media,
    onChange: (text, edit) => {
      props.onChange(text, props.attachKey ? edit : undefined);
      highlighted.set(0);
    },
    onSend: (swap) => submit(swap),
  });
  let wrappedAt: number | undefined;
  effect(() => {
    const text = props.draft;
    editor.load(text);
    if (text.includes("\n")) stacked.set(true);
    else if (wrappedAt === undefined || text.length < wrappedAt || !text) {
      wrappedAt = undefined;
      stacked.set(false);
    }
  });
  effect(() => editor.setSendKey(prefs().sendKey, canSteer()));
  effect(() => {
    const target = draftTarget();
    if (!target || !draftFocusRequested(target)) return;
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
  const catalogKey = computed(() => {
    const project = props.project;
    return project && props.agentId && isOnline(project.envId) ? [project.envId, project.projectId, props.threadId ?? "", props.agentId].join("\n") : "";
  });
  const catalogLoad = resource(
    () => catalogKey() || null,
    async (key) => {
      const { project, agentId } = props;
      if (!project || !agentId) return undefined;
      return { key, view: await workspaceCatalog(project, props.threadId ?? null, agentId) };
    },
  );
  const catalog = () => {
    const loaded = catalogLoad();
    return catalogLoad.state() === "ready" && loaded?.key === catalogKey() && !loaded.view.error ? loaded.view : null;
  };
  const trigger = computed(() => editor.mention()?.open ? editor.mention()?.key : undefined);
  const delegating = signal(false);
  const targets = () => agentsIn(props.envId).filter((agent) => agent.enabled && agent.available);
  const canDelegate = () => props.delegate && catalog()?.canDelegate && agentOf(props.agentId, props.envId)?.available
    && modelSuggestions(targets(), "").length > 0;
  watch(trigger, (key) => { if (key !== "mention") delegating.set(false); });
  const startDelegation = () => {
    if (!canDelegate()) return;
    const text = `${editor.text() ? " " : ""}${t("composer.delegateDraft")} @`;
    editor.session.run(focus("end"));
    delegating.set(true);
    editor.session.run(insertContent({ type: "text", text }));
    editor.session.focus();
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
  const suggestions = computed((): Suggestion[] => {
    const active = editor.mention();
    if (!active?.open) return [];
    if (active.key === "mention" && delegating()) return modelSuggestions(targets(), active.query);
    if (active.key === "slash") {
      const builtins: BuiltinCommand[] = [{ name: "model", detail: t("composer.cmd.model"), token: "", run: () => picker.set({}) }];
      if (props.plan) {
        builtins.push(props.plan.active
          ? { name: "default", detail: t("composer.cmd.default"), token: "", atStartOnly: true, run: () => props.plan?.onChange(false) }
          : { name: "plan", detail: t("composer.cmd.plan"), token: "", atStartOnly: true, run: () => props.plan?.onChange(true) });
      }
      if (props.onClear) builtins.push({ name: "clear", detail: t("composer.cmd.clear"), token: "", atStartOnly: true, run: () => props.onClear?.() });
      if (props.threadId && agentOf(props.agentId, props.envId)?.capabilities.compact) {
        builtins.push({ name: "compact", detail: t("composer.cmd.compact"), token: "/compact", atStartOnly: true });
      }
      if (props.sideCommand) {
        builtins.push({ name: "side", detail: t("composer.cmd.side"), token: "/side", atStartOnly: true });
        builtins.push({ name: "btw", detail: t("composer.cmd.btw"), token: "/btw", atStartOnly: true });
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
      ...threadSuggestions(threads(), props.envId, active.query, (thread) => projectOf(thread)?.name, props.threadId ?? undefined),
      ...modelSuggestions(agentsIn(props.envId), active.query),
      ...(searchedPaths() ?? []),
    ];
  });
  const choose = (entry: Suggestion) => {
    editor.choose(entry);
    highlighted.set(0);
    if (entry.kind === "command") entry.run?.();
  };
  const listOpen = () => suggestions().length > 0;
  const submit = (swap = false) => {
    if (editor.session.composing) return;
    const entry = suggestions()[highlighted()];
    if (entry) choose(entry);
    else if (!props.disabled) props.onSend(editor.text(), mode(swap));
  };
  watch(searchedPaths, (found) => {
    if (found && !suggestions().length) editor.closeList();
  });
  effect(() => {
    if (trigger() === "slash" && !catalogLoad.loading() && !suggestions().length) editor.closeList();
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
        class="relative w-full rounded-(--radius-composer)"
        classList={{ "ring-2 ring-focus/50": dragging() && attachKey() !== null }}
        onLayout={({ bounds }) => barBounds.set(bounds)}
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
          <DraftAttachments envId={props.envId} items={media()} onRemove={editor.removeAttachment} testID={`${props.barID}-attachments`} />
          <View
            class="min-w-0"
            classList={{ "flex-1": !tall(), "mb-2 w-full pr-1": tall() }}
            style={tall() ? undefined : { marginLeft: props.attachments ? 28 : 0 }}
          >
            <RichEditor
              editor={editor.session}
              testID={props.inputID}
              placeholder={props.placeholder}
              autoFocus={props.autoFocus}
              hasAttachmentButton={props.attachments === true}
              pasteMaxSize={MAX_UPLOAD_BYTES}
              onPasteFiles={attachKey() ? pasteFiles : undefined}
              stacked={tall()}
              roomy={props.roomy}
              onContentSizeChange={({ contentSize }) => {
                if (contentSize.height > 32 && !tall() && props.draft) {
                  wrappedAt = props.draft.length;
                  stacked.set(true);
                }
              }}
            />
          </View>
          <If when={props.attachments}>
            <View class="absolute bottom-2 left-2 shrink-0">
              <PlusButton
                testID={props.plusID}
                onDelegate={canDelegate() ? startDelegation : undefined}
                onReference={() => {
                  editor.session.run(insertContent({ type: "text", text: editor.text() ? " @" : "@" }));
                  editor.session.focus();
                }}
                onPickFiles={attachKey() && allowFiles() ? () => attachFiles(() => composerDrafts.pickFiles(MAX_UPLOAD_BYTES)) : undefined}
                onPickImages={attachKey() ? () => intake(composerDrafts.pickImages) : undefined}
              />
            </View>
          </If>
          <View
            class="min-w-0 shrink-0 flex-row items-center justify-end gap-1"
            classList={{
              "max-w-[35%]": !tall(),
              "max-w-full self-end pr-2": tall(),
              "pl-10": tall() && props.attachments === true,
              "pl-2": tall() && props.attachments !== true,
            }}
          >
            <If when={props.plan?.active}>
              <Chip
                testID={props.planID ?? "plan-mode"}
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
                identity={props.threadId}
                stop={props.showStop === true}
                mode={mode(alternate())}
                canSteer={canSteer()}
                alternate={alternate()}
                disabled={props.disabled}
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
          <View testID={props.controlsID} class="mt-1 h-6 w-full flex-row items-center justify-end gap-1" style={{ paddingHorizontal: composerInset }}>
            <View class="min-w-0 flex-1 flex-row">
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
