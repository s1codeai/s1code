import { platform, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, type SettingEntry } from "../rows";
import { agentsIn, hasPermission } from "../../../store/session";
import { saveChatDefaults, type ChatDefaultsPatch } from "../../../store/settings";
import { setProjectAgent } from "../../../store/threads";
import type { ActionResult, FollowUp, PermissionMode } from "../../../store/types";
import { Segmented } from "../../../ui/Segmented";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import type { SelectOption } from "../../../ui/Select";
import { permissionHint, permissionLabel } from "../../composer/Composer";
import { supportedMode } from "../../composer/permission";
import { persist } from "../../../shared/feedback";
import { sendShortcuts } from "../../../shared/shortcuts";
import { keyParts } from "../../../ui/keys";
import { scopedSettings, settingsWritable, settingsProject, settingsProjectId, settingsTarget } from "../../environments/target";
import { SettingsScope } from "../SettingsScope";
import { defaultPrefs, prefs, setPref } from "../prefs";

const rows = {
  defaultAgent: settingText("settings.defaultAgent"),
  defaultPermission: settingText("settings.defaultPermission"),
  defaultWorkspace: settingText("settings.worktree.defaultWorkspace", { aliases: ["new.worktree.current", "new.worktree.new"] }),
  startFromOrigin: settingText("settings.worktree.startFromRemoteDefault", { aliases: ["new.worktree.startFromOrigin"] }),
  sendKey: settingText("settings.sendKey"),
  followUp: settingText("settings.followUp"),
  continueAfterRestart: settingText("settings.continueAfterRestart"),
};

export const chatRows = () => Object.values(rows);
export const startFromOriginEntry = rows.startFromOrigin;

type Placement = "local" | "worktree";
type Origin = "remote" | "local";
const placement = (worktree: boolean): Placement => worktree ? "worktree" : "local";
const origin = (remote: boolean): Origin => remote ? "remote" : "local";

const permissionWire: Record<PermissionMode, NonNullable<ChatDefaultsPatch["permission_mode"]>> = {
  approvalRequired: "approval-required",
  autoAcceptEdits: "auto-accept-edits",
  auto: "auto",
  fullAccess: "full-access",
};

const overrides = () => scopedSettings().projectChatDefaults.find(({ projectId }) => projectId === settingsProjectId());
const save = (patch: ChatDefaultsPatch) => saveChatDefaults(settingsTarget(), patch, settingsProjectId() ?? undefined);

const inherit = "";
type DefaultRowProps<V extends string> = {
  entry: SettingEntry;
  testID: string;
  description?: string;
  machineValue: V;
  machineLabel?: string;
  currentLabel?: (value: V) => string;
  projectValue?: V | null;
  machineOnly?: boolean;
  writable?: boolean;
  reset?: { visible: boolean; disabled: boolean; save: () => Promise<ActionResult> };
  options: SelectOption<V>[];
  save: (value: V | null) => Promise<ActionResult>;
};

function DefaultRow<V extends string>(props: DefaultRowProps<V>) {
  const projectScoped = () => !props.machineOnly && settingsProjectId() !== null;
  const label = () => props.machineLabel ?? props.options.find(({ value }) => value === props.machineValue)?.label ?? props.machineValue;
  const current = () => projectScoped() ? props.projectValue ?? inherit : props.machineValue;
  const options = (): SelectOption<V | "">[] => {
    const value = current();
    const inherited: SelectOption<""> = { value: inherit, label: t("settings.scope.inherit"), detail: label() };
    const choices = projectScoped() ? [inherited, ...props.options] : props.options;
    return value && !choices.some((option) => option.value === value)
      ? [...choices, { value, label: props.currentLabel?.(value) ?? value, disabled: true }]
      : choices;
  };
  return (
    <SelectRow<V | "">
      entry={props.entry}
      testID={props.testID}
      description={props.description}
      reset={props.reset}
      effect={projectScoped() ? t("settings.scope.inherited", { value: label() }) : undefined}
      disabled={!(props.writable ?? settingsWritable())}
      value={current()}
      options={options()}
      save={(value) => props.save(value === inherit ? null : value)}
    />
  );
}

export function StartFromOriginRow(props: { machineOnly?: boolean }) {
  const remote = () => overrides()?.startFromOrigin;
  return (
    <DefaultRow<Origin>
      entry={rows.startFromOrigin}
      description={t("settings.worktree.startFromRemoteHint")}
      testID="setting-worktrees-start-from-origin"
      machineOnly={props.machineOnly}
      machineValue={origin(scopedSettings().newWorktreesStartFromOrigin)}
      projectValue={remote() == null ? null : origin(remote() === true)}
      options={[
        { value: "remote", label: t("settings.autoPullOn") },
        { value: "local", label: t("settings.autoPullOff") },
      ]}
      save={(value) => saveChatDefaults(settingsTarget(), { start_from_origin: value === null ? null : value === "remote" },
        props.machineOnly ? undefined : settingsProjectId() ?? undefined)}
    />
  );
}

function ChatDefaults() {
  const enabled = () => agentsIn(settingsTarget()).filter((agent) => agent.enabled);
  const defaultAgent = () => scopedSettings().defaultAgentId || enabled()[0]?.agentId || "";
  const selectedAgent = () => settingsProject()?.defaultAgentId || defaultAgent();
  const modes = () => enabled().find((agent) => agent.agentId === selectedAgent())?.capabilities.permissionModes ?? [];
  const worktree = () => overrides()?.defaultToWorktree;
  const saveAgent = (value: string | null) => {
    const project = settingsProject();
    return project ? setProjectAgent(project, value ?? "") : save({ agent_id: value });
  };
  return (
    <SettingGroup label={t("settings.group.newChats")}>
      <DefaultRow
        entry={rows.defaultAgent}
        writable={settingsProjectId() ? hasPermission(settingsTarget(), "operate") : settingsWritable()}
        testID="setting-default-agent"
        machineValue={defaultAgent()}
        projectValue={settingsProject()?.defaultAgentId}
        options={enabled().map((agent) => ({ value: agent.agentId, label: agent.name }))}
        save={saveAgent}
      />
      <DefaultRow<PermissionMode>
        entry={rows.defaultPermission}
        description={t("settings.defaultPermissionHint")}
        testID="setting-default-permission"
        machineLabel={permissionLabel(scopedSettings().defaultPermission)}
        currentLabel={permissionLabel}
        machineValue={supportedMode(modes(), scopedSettings().defaultPermission)}
        projectValue={overrides()?.permissionMode}
        options={modes().map((mode) => ({ value: mode, label: permissionLabel(mode), description: permissionHint(mode) }))}
        save={(value) => save({ permission_mode: value === null ? null : permissionWire[value] })}
      />
      <DefaultRow<Placement>
        entry={rows.defaultWorkspace}
        description={t("settings.worktree.defaultWorkspaceHint")}
        testID="setting-default-workspace"
        machineValue={placement(scopedSettings().defaultToWorktree)}
        projectValue={worktree() == null ? null : placement(worktree() === true)}
        options={[
          { value: "local", label: t("new.worktree.current") },
          { value: "worktree", label: t("new.worktree.new") },
        ]}
        save={(mode) => save({ mode })}
      />
      <StartFromOriginRow />
    </SettingGroup>
  );
}

export function ChatPage() {
  const restart = () => {
    const enabled = overrides()?.continueAfterRestart;
    if (enabled == null) return null;
    return enabled ? "on" : "off";
  };
  const valid = () => settingsProjectId() === null || settingsProject() !== undefined;
  return (
    <View testID="settings-page-chat">
      <SettingsHeader title={t("settings.page.chat")} titleTrailing={<SettingsScope projectTestID="settings-chat-project" />} />
      <If when={valid()} else={<SettingGroup><SettingRow title={t("settings.scope.unavailable")} /></SettingGroup>}>
        <ChatDefaults />
      </If>
      <If when={valid()}>
        <SettingGroup label={t("settings.group.general")}>
          <DefaultRow<"on" | "off">
            entry={rows.continueAfterRestart}
            description={t("settings.continueAfterRestartHint")}
            testID="setting-continue-after-restart"
            machineValue={scopedSettings().continueAfterRestart ? "on" : "off"}
            projectValue={restart()}
            options={[
              { value: "on", label: t("settings.autoPullOn") },
              { value: "off", label: t("settings.autoPullOff") },
            ]}
            save={(value) => save({ continue_after_restart: value === null ? null : value === "on" })}
          />
        </SettingGroup>
      </If>
      <SettingGroup label={t("settings.group.composer")}>
        <Row
          entry={rows.sendKey}
          reset={{ visible: prefs().sendKey !== defaultPrefs.sendKey, save: () => setPref("sendKey", defaultPrefs.sendKey) }}
          description={t("settings.sendKeyHint")}
        >
          <Segmented
            testID="setting-send-key"
            label={t("settings.sendKey")}
            value={prefs().sendKey}
            options={[
              { value: "enter", label: t("settings.sendEnter"), testID: "send-enter" },
              { value: "mod-enter", label: platform.os === "windows" ? keyParts(sendShortcuts["mod-enter"]).join("+") : t("settings.sendModEnter"), testID: "send-mod-enter" },
            ]}
            onChange={(value) => persist(setPref("sendKey", value))}
          />
        </Row>
        <If when={valid()}>
          <DefaultRow<FollowUp>
            entry={rows.followUp}
            description={t("settings.followUpHint")}
            testID="setting-follow-up"
            reset={{
              visible: settingsProjectId() === null && scopedSettings().followUp !== scopedSettings().defaultFollowUp,
              disabled: !settingsWritable(),
              save: () => save({ follow_up: null }),
            }}
            machineValue={scopedSettings().followUp}
            projectValue={overrides()?.followUp}
            options={[
              { value: "queue", label: t("settings.followQueue"), description: t("settings.followQueueHint") },
              { value: "steer", label: t("settings.followSteer"), description: t("settings.followSteerHint") },
            ]}
            save={(value) => save({ follow_up: value })}
          />
        </If>
      </SettingGroup>
    </View>
  );
}
