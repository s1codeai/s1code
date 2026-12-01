import { keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agents,
  approvalsFor,
  cancelRun,
  currentThread,
  currentThreadId,
  currentTurns,
  item,
  currentItemIds,
  sendMessage,
  settings,
  threads,
  updateModel,
  updatePermission,
} from "../../store/client";
import { Chip } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { draftOf, openWorkbench, setDraft } from "../shell/state";
import { failureText } from "../shell/failures";
import { effortLabel, effortsFor, modelName, visibleModels } from "../settings/common";
import { prefs } from "../settings/prefs";
import { DiffCounts } from "../thread/FileList";
import { fileChanges } from "../thread/rows";
import { ApprovalDock } from "./ApprovalDock";
import { QuestionDock } from "./QuestionDock";
import { pendingQuestion } from "./questions";
import { activeMention, insertSuggestion, modelSuggestions, threadSuggestions, type Suggestion } from "./mentions";
import { MentionList, ModelChips } from "./MentionPanel";
import { StatusLine } from "./StatusLine";

export const permissionModes = ["approval-required", "auto-accept-edits", "auto", "full-access"] as const;

export function permissionLabel(mode: string): string {
  switch (mode) {
    case "auto-accept-edits":
      return t("permission.autoEdit");
    case "auto":
      return t("permission.auto");
    case "full-access":
      return t("permission.fullAccess");
    default:
      return t("permission.askEveryTime");
  }
}

export function permissionHint(mode: string): string {
  switch (mode) {
    case "auto-accept-edits":
      return t("permission.autoEditHint");
    case "auto":
      return t("permission.autoHint");
    case "full-access":
      return t("permission.fullAccessHint");
    default:
      return t("permission.askEveryTimeHint");
  }
}

export function report(result: { ok: boolean; code?: string | null }) {
  if (!result.ok) showToast(() => failureText(result.code));
}

export function reportAsync(pending: Promise<{ ok: boolean; code?: string | null }>) {
  pending.then(report).catch(() => showToast(() => failureText(null)));
}

function PermissionMenu() {
  const mode = () => currentThread()?.permissionMode ?? "approval-required";
  return (
    <Menu
      testID="permission-menu"
      label={t("composer.permission")}
      align="end"
      placement="top"
      width="wide"
      trigger={<MenuTrigger testID="permission-menu" label={permissionLabel(mode())} />}
    >
      <Each of={[...permissionModes]}>
        {(option) => (
          <MenuItem
            checkable
            checked={mode() === option()}
            label={permissionLabel(option())}
            description={permissionHint(option())}
            onSelect={() => {
              if (option() !== mode()) reportAsync(updatePermission(option()));
            }}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuNote text={t("permission.inheritNote")} />
    </Menu>
  );
}

export function EffortMenu(props: { efforts: string[]; effort: string; testID: string; onChoose: (effort: string) => void }) {
  return (
    <If when={props.efforts.length > 0}>
      <Menu
        testID={props.testID}
        label={t("settings.model.effort")}
        align="end"
        placement="top"
        width="narrow"
        trigger={<MenuTrigger testID={props.testID} label={props.effort ? effortLabel(props.effort) : t("composer.effortDefault")} />}
      >
        <MenuNote text={t("settings.model.effort")} />
        <MenuItem
          testID={`${props.testID}-default`}
          checkable
          checked={!props.effort}
          label={t("settings.model.agentDefault")}
          onSelect={() => props.onChoose("")}
        />
        <Each of={props.efforts}>
          {(entry) => (
            <MenuItem
              testID={`${props.testID}-${entry()}`}
              checkable
              checked={props.effort === entry()}
              label={effortLabel(entry())}
              onSelect={() => props.onChoose(entry())}
            />
          )}
        </Each>
      </Menu>
    </If>
  );
}

function AgentMenu() {
  const thread = () => currentThread();
  const agent = () => agents().find((candidate) => candidate.agentId === thread()?.agentId);
  const model = () => thread()?.modelId ?? "";
  const effort = () => thread()?.effort ?? "";
  const agentName = () => agent()?.name ?? thread()?.agentId ?? "";
  const label = () => (model() ? modelName(agent(), model()) : agentName());
  const choose = (nextModel: string, nextEffort: string) => {
    const allowed = effortsFor(agent(), nextModel);
    reportAsync(updateModel(nextModel, nextEffort && allowed.includes(nextEffort) ? nextEffort : ""));
  };
  return (
    <>
      <Menu testID="agent-menu" label={t("composer.agent")} align="end" placement="top" trigger={<MenuTrigger testID="agent-menu" label={label()} />}>
        <MenuNote text={agentName()} />
        <MenuItem testID="model-default" checkable checked={!model()} label={t("settings.model.agentDefault")} onSelect={() => choose("", effort())} />
        <Each of={visibleModels(agent())} key={(entry) => entry.modelId}>
          {(entry) => (
            <MenuItem
              testID={`model-${entry().modelId}`}
              checkable
              checked={model() === entry().modelId}
              label={entry().name}
              onSelect={() => choose(entry().modelId, effort())}
            />
          )}
        </Each>
        <MenuSeparator />
        <MenuNote text={t("agent.switchNote")} />
      </Menu>
      <EffortMenu testID="effort-menu" efforts={effortsFor(agent(), model())} effort={effort()} onChoose={(next) => choose(model(), next)} />
    </>
  );
}

function PlusMenu() {
  return (
    <Menu
      testID="plus-menu"
      label={t("composer.add")}
      placement="top"
      trigger={
        <View
          testID="plus-menu"
          class="group size-[26px] items-center justify-center rounded-full bg-surface-2 hover:bg-surface-3 aria-expanded:bg-surface-3"
        >
          <Icon name="plus" size={14} tone="2" hoverTone="1" />
        </View>
      }
    >
      <MenuItem label={t("composer.addFiles")} disabled />
      <MenuItem label={t("composer.referenceFile")} disabled />
    </Menu>
  );
}

function Dock() {
  const pending = () => approvalsFor(currentThreadId());
  const question = () => pendingQuestion(currentItemIds().map((id) => item(id)));
  const changes = () => fileChanges(currentItemIds().map((id) => item(id)).filter((value) => value !== undefined));
  const totals = () => changes().reduce((sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }), { added: 0, removed: 0 });
  return (
    <If
      when={pending()[0]}
      else={
        <If
          when={question()}
          else={
            <If when={changes().length > 0}>
              <View class="flex-row flex-wrap gap-1.5">
                <Chip accessibilityLabel={t("chip.changes")} onPress={() => openWorkbench("changes", changes()[0]?.path)} testID="chip-changes">
                  <Txt>{t("chip.changes")}</Txt>
                  <DiffCounts added={totals().added} removed={totals().removed} />
                </Chip>
              </View>
            </If>
          }
        >
          {(value) => <QuestionDock question={value()} />}
        </If>
      }
    >
      {(approval) => <ApprovalDock approval={approval()} />}
    </If>
  );
}

export function Composer() {
  const composing = signal(false);
  const sending = signal(false);
  const busy = () => {
    const status = currentThread()?.status;
    const running = currentTurns().some((turn) => turn.endedAt == null);
    return running && (status === "running" || status === "waiting_approval");
  };
  const draft = () => draftOf(currentThreadId());
  const caret = signal(0);
  const highlighted = signal(0);
  const dismissed = signal<string | null>(null);
  const selection = signal<{ start: number } | undefined>(undefined);
  const mention = () => activeMention(draft(), caret());
  const suggestions = (): Suggestion[] => {
    const active = mention();
    if (!active || dismissed() === `${active.start}:${active.query}`) return [];
    return [
      ...modelSuggestions(agents(), active.query),
      ...threadSuggestions(threads(), active.query, currentThreadId() ?? undefined),
    ];
  };
  const listOpen = () => suggestions().length > 0;
  const choose = (suggestion: Suggestion) => {
    const active = mention();
    if (!active) return;
    const next = insertSuggestion(draft(), active, suggestion);
    setDraft(currentThreadId(), next.text);
    caret.set(next.caret);
    selection.set({ start: next.caret });
    highlighted.set(0);
  };
  const move = (step: number) => {
    const count = suggestions().length;
    if (count > 0) highlighted.set((highlighted() + step + count) % count);
  };
  let unbindList: (() => void) | null = null;
  const bindList = (open: boolean) => {
    if (open && !unbindList) {
      unbindList = keymap.bind(
        {
          up: () => move(-1),
          down: () => move(1),
          tab: () => {
            const entry = suggestions()[highlighted()];
            if (entry) choose(entry);
          },
          escape: () => {
            const active = mention();
            if (active) dismissed.set(`${active.start}:${active.query}`);
          },
        },
        { when: "always" },
      );
    } else if (!open && unbindList) {
      unbindList();
      unbindList = null;
    }
    return open;
  };
  const send = async () => {
    const entry = suggestions()[highlighted()];
    if (entry) {
      choose(entry);
      return;
    }
    if (composing() || sending()) return;
    const text = draft();
    const threadId = currentThreadId();
    if (!text.trim()) return;
    sending.set(true);
    try {
      const result = await sendMessage(text);
      if (result.ok) setDraft(threadId, "");
      else report(result);
    } catch {
      report({ ok: false });
    } finally {
      sending.set(false);
    }
  };
  return (
    <View testID="composer" class="w-full max-w-[748px] self-center gap-2">
      <If when={bindList(listOpen())} else={<Dock />}>
        <MentionList suggestions={suggestions()} highlighted={highlighted()} onChoose={choose} />
      </If>
      <ModelChips draft={draft()} onChange={(text) => setDraft(currentThreadId(), text)} />
      <Frame kind="composer">
        <Input
          testID="composer-input"
          value={draft()}
          placeholder={busy() ? (settings().followUp === "steer" ? t("composer.steer") : t("composer.queue")) : t("composer.followUp")}
          sendKey={prefs().sendKey}
          onChange={(value) => {
            setDraft(currentThreadId(), value);
            highlighted.set(0);
          }}
          onCaretChange={(position) => caret.set(position)}
          selectedRange={selection()}
          onSubmit={() => void send()}
          onComposingChange={(active) => composing.set(active)}
        />
        <View class="flex-row items-center gap-0.5 pt-1">
          <PlusMenu />
          <View class="flex-1" />
          <PermissionMenu />
          <AgentMenu />
          <View class="ml-1">
            <If
              when={busy()}
              else={
                <IconButton
                  icon="arrow-up"
                  variant="solid"
                  label={t("composer.send")}
                  disabled={!draft().trim() || sending()}
                  onPress={() => void send()}
                  testID="send"
                />
              }
            >
              <IconButton icon="stop" variant="solid" label={t("composer.stop")} onPress={() => reportAsync(cancelRun())} testID="stop" />
            </If>
          </View>
        </View>
      </Frame>
      <StatusLine />
    </View>
  );
}
