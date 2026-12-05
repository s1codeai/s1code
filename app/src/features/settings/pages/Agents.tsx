import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, agentEnabled, defaultModel } from "../rows";
import { formatAge } from "../../../i18n/format";
import {
  agentSettings,
  agents,
  refreshAgents,
  saveAgentSettings,
  saveMaintenance,
  settings,
  source,
  type AgentKind,
  type AgentStatus,
  type AgentView,
} from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Glyph } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { Select } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../shell/feedback";
import { openSetting } from "../navigation";
import { saveSetting } from "../save";
import { statusGlyph, statusText } from "../common";

const checking = signal(false);

function checkAll() {
  checking.set(true);
  persist(refreshAgents().finally(() => checking.set(false)));
}

type KindDetails = { homeVariable: string | null; homePlaceholder: string; argsPlaceholder: string; signInCommand: string };

const kindDetails: Record<AgentKind, KindDetails> = {
  claude: { homeVariable: "CLAUDE_CONFIG_DIR", homePlaceholder: "~/.claude", argsPlaceholder: "--fallback-model sonnet", signInCommand: "claude /login" },
  codex: { homeVariable: "CODEX_HOME", homePlaceholder: "~/.codex", argsPlaceholder: "-c model_verbosity=low", signInCommand: "codex login" },
  agy: { homeVariable: null, homePlaceholder: "", argsPlaceholder: "", signInCommand: "agy" },
  fake: { homeVariable: null, homePlaceholder: "~/.codex", argsPlaceholder: "--fallback-model sonnet", signInCommand: "claude /login" },
};

const rows = {
  healthInterval: settingText("settings.healthInterval"),
  checkAll: settingText("settings.checkAll"),
};

function agentRows(agent: AgentView) {
  const scope = { scope: agent.agentId, context: agent.name };
  return {
    enabled: agentEnabled(agent),
    executable: settingText("settings.agent.executable", scope),
    configDir: settingText("settings.agent.configDir", scope),
    launchArgs: settingText("settings.agent.launchArgs", scope),
    env: settingText("settings.agent.env", { ...scope, aliases: ["settings.agent.addVar"] }),
    status: settingText("settings.agent.status", { ...scope, aliases: ["settings.agent.checkNow"] }),
  };
}

export const agentsRows = () => [
  ...agents().flatMap((agent) => {
    const entries = agentRows(agent);
    if (!agent.enabled) return [entries.enabled];
    return [
      entries.enabled, entries.executable, ...(homeVariable(agent) ? [entries.configDir] : []),
      entries.launchArgs, entries.env, entries.status,
    ];
  }),
  ...Object.values(rows),
];

const homeVariable = (agent: AgentView) => kindDetails[agent.kind].homeVariable;
const homePlaceholder = (agent: AgentView) => kindDetails[agent.kind].homePlaceholder;
const argsPlaceholder = (agent: AgentView) => kindDetails[agent.kind].argsPlaceholder;

function checkedHint(agent: AgentView): string {
  return agent.checkedAt != null ? t("settings.agent.checkedAt", { age: formatAge(agent.checkedAt, Date.now()) }) : "";
}

const statusHints: Record<AgentStatus, (agent: AgentView) => string> = {
  unauthenticated: (agent) => t("settings.agent.signInHint", { command: kindDetails[agent.kind].signInCommand }),
  notInstalled: () => t("settings.agent.missingHint"),
  checking: () => t("settings.status.checking"),
  ready: checkedHint,
  disabled: checkedHint,
};

function statusHint(agent: AgentView): string {
  return statusHints[agent.status](agent);
}

function Status(props: { agent: AgentView }) {
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Glyph kind={statusGlyph(props.agent)} />
      <Txt size="small" tone="3" shrink>
        {props.agent.version && props.agent.status !== "notInstalled"
          ? t("settings.agent.statusVersion", { status: statusText(props.agent), version: props.agent.version })
          : statusText(props.agent)}
      </Txt>
    </View>
  );
}

function EnvEditor(props: { agent: AgentView }) {
  const blanks = signal(0);
  const saved = () => agentSettings(props.agent.agentId).env;
  const save = (env: { key: string; value: string }[]) => saveSetting(saveAgentSettings(props.agent.agentId, { env }));
  const setAt = (index: number, change: { key?: string; value?: string }) => {
    const list = saved().map((pair) => ({ ...pair }));
    const current = list[index];
    if (!current) return;
    list[index] = { ...current, ...change };
    save(list);
  };
  const remove = (index: number) => save(saved().filter((_, i) => i !== index));
  const addBlank = (key: string, value: string) => {
    if (!key.trim()) return;
    blanks.update((n) => Math.max(0, n - 1));
    save([...saved(), { key: key.trim(), value }]);
  };
  return (
    <View class="gap-1.5 pt-2.5">
      <Each of={saved()} key={(pair) => pair.key}>
        {(pair, index) => (
          <View class="flex-row items-center gap-1.5">
            <TextField
              mono
              width="small"
              label={t("settings.agent.envKey")}
              placeholder={t("settings.agent.envKeyPlaceholder")}
              value={pair().key}
              onCommit={(key) => (key.trim() ? setAt(index(), { key: key.trim() }) : remove(index()))}
            />
            <Txt tone="4">{t("settings.agent.envEquals")}</Txt>
            <TextField
              mono
              width="full"
              label={t("settings.agent.envValue")}
              placeholder={t("settings.agent.envValuePlaceholder")}
              value={pair().value}
              onCommit={(value) => setAt(index(), { value })}
            />
            <IconButton icon="close" size={26} iconSize={14} label={t("settings.agent.removeVar")} onPress={() => remove(index())} />
          </View>
        )}
      </Each>
      <Each of={Array.from({ length: blanks() }, (_, i) => i)}>
        {() => {
          const key = signal("");
          return (
            <View class="flex-row items-center gap-1.5">
              <TextField
                mono
                width="small"
                label={t("settings.agent.envKey")}
                placeholder={t("settings.agent.envKeyPlaceholder")}
                value=""
                onCommit={(value) => key.set(value)}
              />
              <Txt tone="4">{t("settings.agent.envEquals")}</Txt>
              <TextField
                mono
                width="full"
                label={t("settings.agent.envValue")}
                placeholder={t("settings.agent.envValuePlaceholder")}
                value=""
                onCommit={(value) => addBlank(key(), value)}
              />
              <IconButton
                icon="close"
                size={26}
                iconSize={14}
                label={t("settings.agent.removeVar")}
                onPress={() => blanks.update((n) => Math.max(0, n - 1))}
              />
            </View>
          );
        }}
      </Each>
      <View class="flex-row">
        <Button
          variant="outline"
          icon="plus"
          label={t("settings.agent.addVar")}
          onPress={() => blanks.update((n) => n + 1)}
          testID={`agent-${props.agent.agentId}-add-env`}
        />
      </View>
    </View>
  );
}

function AgentCard(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id());
  const live = () => source() === "live";
  const entries = () => agentRows(props.agent);
  return (
    <SettingGroup testID={`agent-${id()}`}>
      <Row entry={entries().enabled} title={props.agent.name} detail={<Status agent={props.agent} />}>
        <If when={props.agent.enabled}>
          <Button label={t("settings.agent.openModels")} testID={`agent-${id()}-open-models`} onPress={() => openSetting("models", defaultModel(props.agent).id)} />
        </If>
        <Switch
          testID={`agent-${id()}-enabled`}
          label={t("settings.agent.enabled", { agent: props.agent.name })}
          checked={props.agent.enabled}
          disabled={!live()}
          onChange={(checked) => saveSetting(saveAgentSettings(id(), { enabled: checked }))}
        />
      </Row>
      <If when={props.agent.enabled}>
        <Row entry={entries().executable} description={t("settings.agent.executableHint")}>
          <TextField
            mono
            testID={`agent-${id()}-binary`}
            label={t("settings.agent.executable")}
            placeholder={props.agent.kind}
            value={config().binaryPath}
            onCommit={(value) => saveSetting(saveAgentSettings(id(), { binaryPath: value }))}
          />
        </Row>
        <If when={homeVariable(props.agent)}>
          {(variable) => (
            <Row entry={entries().configDir} description={t("settings.agent.configDirHint", { variable: variable(), path: homePlaceholder(props.agent) })}>
              <TextField
                mono
                testID={`agent-${id()}-home`}
                label={t("settings.agent.configDir")}
                placeholder={homePlaceholder(props.agent)}
                value={config().homeDir}
                onCommit={(value) => saveSetting(saveAgentSettings(id(), { homeDir: value }))}
              />
            </Row>
          )}
        </If>
        <Row
          entry={entries().launchArgs}
          description={t("settings.agent.launchArgsHint")}
          reset={{
            visible: config().launchArgs.trim() !== "",
            disabled: !live(),
            action: () => saveSetting(saveAgentSettings(id(), { launchArgs: "" })),
          }}
        >
          <TextField
            mono
            testID={`agent-${id()}-args`}
            label={t("settings.agent.launchArgs")}
            placeholder={argsPlaceholder(props.agent)}
            value={config().launchArgs}
            onCommit={(value) => saveSetting(saveAgentSettings(id(), { launchArgs: value }))}
          />
        </Row>
        <Row entry={entries().env} description={t("settings.agent.envHint")} body={<EnvEditor agent={props.agent} />} />
        <Row entry={entries().status} description={statusHint(props.agent)}>
          <Button
            variant="outline"
            icon="refresh"
            label={t("settings.agent.checkNow")}
            disabled={!live() || checking()}
            onPress={checkAll}
            testID={`agent-${id()}-check`}
          />
        </Row>
      </If>
    </SettingGroup>
  );
}

export function AgentsPage() {
  return (
    <View testID="settings-page-agents">
      <SettingsHeader title={t("settings.page.agents")} description={t("settings.agentsHint")} />
      <If
        when={agents().length > 0}
        else={
          <View class="pt-6">
            <SettingCard>
              <SettingRow title={t("settings.agent.none")} description={t("settings.agent.noneHint")} />
            </SettingCard>
          </View>
        }
      >
        <Each of={agents()} key={(agent) => agent.agentId}>
          {(agent) => <AgentCard agent={agent()} />}
        </Each>
      </If>
      <SettingGroup label={t("settings.group.health")}>
        <Row entry={rows.healthInterval} effect={t("settings.effect.health")} description={t("settings.healthIntervalHint")}>
          <Select
            testID="setting-health-interval"
            label={t("settings.healthInterval")}
            value={String(settings().healthCheckMinutes)}
            disabled={source() !== "live"}
            options={[1, 5, 15, 30, 60].map((n) => ({ value: String(n), label: t("settings.minutes", { n }) }))}
            onChange={(value) => saveSetting(saveMaintenance({ healthCheckMinutes: Number(value) }))}
          />
        </Row>
        <Row entry={rows.checkAll} description={t("settings.checkAllHint")}>
          <Button
            variant="outline"
            icon="refresh"
            label={t("settings.agent.checkNow")}
            disabled={source() !== "live" || checking()}
            onPress={checkAll}
            testID="agents-check-all"
          />
        </Row>
      </SettingGroup>
    </View>
  );
}
