import { computed, effect, signal, untracked, View } from "nsh";
import { RichEditor } from "../../ui/RichEditor";
import { t } from "nsh/i18n";
import {
  agents,
  approvalsFor,
  projectOf,
  settings,
  threads,
  switchAgent,
} from "../../store/client";
import { Frame } from "../../ui/Frame";
import { IconButton } from "../../ui/IconButton";
import { createComposerEditor } from "./editor";
import { modelSuggestions, threadSuggestions, type Suggestion } from "./mentions";
import { MentionList } from "./MentionPanel";
import { pendingQuestion } from "./questions";
import { QuestionDock } from "./QuestionDock";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { report, reportAsync } from "../shell/feedback";
import { draftOf, setDraft } from "../shell/state";
import { modelName } from "../settings/common";
import { prefs } from "../settings/prefs";
import { mainScope, scopedTestId, ThreadScopeContext } from "../thread/scope";
import { newSideChat, sideQuestion } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { EnvBar } from "./EnvBar";
import { supportedMode } from "./permission";
import { ModelPicker } from "./ModelPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

function Dock() {
  const scope = ThreadScopeContext();
  const pending = () => approvalsFor(scope.threadId());
  const question = () => pendingQuestion(scope.itemIds().map((id) => scope.item(id)));
  return (
    <If when={pending()[0]} else={<If when={question()}>{(value) => <QuestionDock question={value()} />}</If>}>
      {(approval) => <ApprovalDock approval={approval()} />}
    </If>
  );
}

export function PlusButton(props: { testID: string }) {
  return (
    <View class="size-6 shrink-0">
      <Menu
        testID={props.testID}
        label={t("composer.add")}
        placement="top"
        hitSlop={10}
        trigger={<MenuIconTrigger icon="plus" size={24} iconSize={14} variant="round" testID={props.testID} />}
      >
        <MenuItem label={t("composer.addFiles")} disabled />
        <MenuItem label={t("composer.referenceFile")} disabled />
      </Menu>
    </View>
  );
}

export function SendButton(props: { busy: boolean; disabled: boolean; testID: string; stopTestID?: string; onSend: () => void; onStop?: () => void }) {
  return (
    <If
      when={props.busy}
      else={
        <IconButton
          icon="arrow-up"
          variant="solid"
          size={24}
          iconSize={14}
          label={t("composer.send")}
          tooltip={<Tip label={t("composer.send")} shortcut={prefs().sendKey === "mod-enter" ? "mod+enter" : "enter"} placement="top" />}
          disabled={props.disabled}
          onPress={props.onSend}
          testID={props.testID}
        />
      }
    >
      <IconButton icon="stop" variant="solid" size={24} iconSize={14} label={t("composer.stop")} onPress={() => props.onStop?.()} testID={props.stopTestID ?? "stop"} />
    </If>
  );
}

function ThreadPicker() {
  const scope = ThreadScopeContext();
  const thread = () => scope.thread();
  const parent = () => {
    const id = thread()?.parentThreadId;
    return id ? threads().find((candidate) => candidate.threadId === id) : undefined;
  };
  return (
    <ModelPicker
      catalog={agents()}
      testID={scopedTestId(scope, "agent-menu")}
      agentId={thread()?.agentId}
      model={thread()?.modelId ?? ""}
      effort={thread()?.effort ?? ""}
      permission={thread()?.permissionMode ?? "approvalRequired"}
      permissionCeiling={parent()?.permissionMode}
      plan={thread()?.interactionMode === "plan"}
      planLocked={parent()?.interactionMode === "plan"}
      onPlan={(plan) => reportAsync(scope.setPlanMode(plan))}
      agentLockReason={thread()?.parentThreadId ? t("agent.childLocked") : thread()?.busy ? t("agent.busyLocked") : undefined}
      switchingContext
      onChoose={(id, model, effort) => {
        const current = thread();
        const next = agents().find((candidate) => candidate.agentId === id);
        if (!current || !next) return;
        if (current.agentId === id) reportAsync(scope.updateModel(model, effort));
        else reportAsync(switchAgent(current, next, supportedMode(next.capabilities.permissionModes, current.permissionMode), model, effort));
      }}
      onPermission={(mode) => {
        if (mode !== thread()?.permissionMode) reportAsync(scope.updatePermission(mode));
      }}
    />
  );
}

export function Composer() {
  const scope = ThreadScopeContext();
  const agent = () => agents().find((a) => a.agentId === scope.thread()?.agentId);
  const sending = signal(false);
  const stacked = signal(false);
  const busy = () => scope.thread()?.busy ?? false;
  const draft = () => draftOf(scope.threadId());
  const highlighted = signal(0);
  const editor = createComposerEditor({
    modelLabel: (instanceId, model) => modelName(agents().find((agent) => agent.agentId === instanceId), model),
    onChange: (text) => {
      setDraft(scope.threadId(), text);
      highlighted.set(0);
    },
    onSend: () => void send(),
  });
  effect(() => {
    const text = draft();
    editor.load(text);
    if (text.includes("\n")) stacked.set(true);
    else if (text.length === 0) stacked.set(false);
  });
  effect(() => editor.setSendKey(prefs().sendKey));
  const suggestions = computed((): Suggestion[] => {
    const active = editor.mention();
    if (!active) return [];
    return [
      ...modelSuggestions(agents(), active.query),
      ...threadSuggestions(threads(), active.query, scope.threadId() ?? undefined),
    ];
  });
  const listOpen = () => (editor.mention()?.open ?? false) && suggestions().length > 0;
  const choose = (entry: Suggestion) => {
    editor.choose(entry);
    highlighted.set(0);
  };
  const move = (step: number) => {
    const count = suggestions().length;
    if (count > 0) highlighted.set((highlighted() + step + count) % count);
  };
  effect(() => {
    if (editor.mention()?.open && suggestions().length === 0) untracked(() => editor.closeList());
  });
  effect(() => {
    const { key, count } = editor.captured();
    if (count === 0) return;
    untracked(() => {
      if (key === "ArrowUp") move(-1);
      else if (key === "ArrowDown") move(1);
      else if (key === "Enter" || key === "Tab") {
        const entry = suggestions()[highlighted()];
        if (entry) choose(entry);
      }
    });
  });
  const send = async () => {
    if (listOpen()) {
      const entry = suggestions()[highlighted()];
      if (entry) choose(entry);
      return;
    }
    if (editor.session.composing || sending()) return;
    const text = editor.text();
    const threadId = scope.threadId();
    if (!text.trim()) return;
    const side = scope === mainScope ? sideQuestion(text) : null;
    sending.set(true);
    try {
      if (side !== null) {
        if (await newSideChat(side)) setDraft(threadId, "");
        return;
      }
      const result = await scope.sendMessage(text);
      if (result.ok) setDraft(threadId, "");
      else report(result);
    } catch {
      report({ ok: false });
    } finally {
      sending.set(false);
    }
  };
  const placeholder = () =>
    busy() ? (settings().followUp === "steer" && agent()?.capabilities.steer ? t("composer.steer") : t("composer.queue")) : t("composer.followUp");
  return (
    <View testID={scopedTestId(scope, "composer")} class="w-full self-center gap-2">
      <If when={listOpen()} else={<Dock />}>
        <MentionList suggestions={suggestions()} highlighted={highlighted()} onChoose={choose} />
      </If>
      <View class="w-full gap-1">
        <Frame kind={stacked() ? "composer-stacked" : "composer"} testID={scopedTestId(scope, "composer-bar")}>
          <View
            class="min-w-0"
            classList={{ "flex-1": !stacked(), "mb-2 w-full pr-1": stacked() }}
            style={stacked() ? undefined : { marginLeft: agent()?.capabilities.attachments ? 28 : 0 }}
          >
            <RichEditor
              editor={editor.session}
              testID={scopedTestId(scope, "composer-input")}
              placeholder={placeholder()}
              hasAttachmentButton={agent()?.capabilities.attachments === true}
              stacked={stacked()}
              onContentSizeChange={({ contentSize }) => {
                if (contentSize.height > 32) stacked.set(true);
                else if (draft().length < 24 && !draft().includes("\n")) stacked.set(false);
              }}
            />
          </View>
          <If when={agent()?.capabilities.attachments}>
            <View class="absolute bottom-2 left-2 shrink-0">
              <PlusButton testID={scopedTestId(scope, "plus-menu")} />
            </View>
          </If>
          <View
            class="min-w-0 shrink-0 flex-row items-center justify-end gap-1"
            classList={{
              "max-w-[35%]": !stacked(),
              "max-w-full self-end pr-2": stacked(),
              "pl-10": stacked() && agent()?.capabilities.attachments === true,
              "pl-2": stacked() && agent()?.capabilities.attachments !== true,
            }}
          >
            <View class="min-w-0 shrink">
              <ThreadPicker />
            </View>
            <SendButton
              busy={busy()}
              disabled={!draft().trim() || sending()}
              testID={scopedTestId(scope, "send")}
              stopTestID={scopedTestId(scope, "stop")}
              onSend={() => void send()}
              onStop={() => reportAsync(scope.cancelRun())}
            />
          </View>
        </Frame>
        <EnvBar root={projectOf(scope.thread())?.workspaceRoot} project={projectOf(scope.thread())?.name} />
      </View>
    </View>
  );
}
