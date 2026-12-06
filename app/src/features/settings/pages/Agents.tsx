import { signal, View } from "nsh";
import { t } from "nsh/i18n";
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
import { SettingBlock, SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../shell/feedback";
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
    <View class="flex-row items-center gap-1.5">
      <Glyph kind={statusGlyph(props.agent)} />
      <Txt size="small" tone="3" lines={1} shrink>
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
  const save = (env: { key: string; value: string }[]) => persist(saveAgentSettings(props.agent.agentId, { env }));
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
  return (
    <SettingGroup testID={`agent-${id()}`}>
      <SettingRow title={props.agent.name} detail={<Status agent={props.agent} />}>
        <Switch
          testID={`agent-${id()}-enabled`}
          label={t("settings.agent.enabled", { agent: props.agent.name })}
          checked={props.agent.enabled}
          disabled={!live()}
          onChange={(checked) => persist(saveAgentSettings(id(), { enabled: checked }))}
        />
      </SettingRow>
      <If when={props.agent.enabled}>
        <SettingRow title={t("settings.agent.executable")} description={t("settings.agent.executableHint")}>
          <TextField
            mono
            testID={`agent-${id()}-binary`}
            label={t("settings.agent.executable")}
            placeholder={props.agent.kind}
            value={config().binaryPath}
            onCommit={(value) => persist(saveAgentSettings(id(), { binaryPath: value }))}
          />
        </SettingRow>
        <If when={homeVariable(props.agent)}>
          {(variable) => (
            <SettingRow title={t("settings.agent.configDir")} description={t("settings.agent.configDirHint", { variable: variable(), path: homePlaceholder(props.agent) })}>
              <TextField
                mono
                testID={`agent-${id()}-home`}
                label={t("settings.agent.configDir")}
                placeholder={homePlaceholder(props.agent)}
                value={config().homeDir}
                onCommit={(value) => persist(saveAgentSettings(id(), { homeDir: value }))}
              />
            </SettingRow>
          )}
        </If>
        <SettingRow title={t("settings.agent.launchArgs")} description={t("settings.agent.launchArgsHint")}>
          <TextField
            mono
            testID={`agent-${id()}-args`}
            label={t("settings.agent.launchArgs")}
            placeholder={argsPlaceholder(props.agent)}
            value={config().launchArgs}
            onCommit={(value) => persist(saveAgentSettings(id(), { launchArgs: value }))}
          />
        </SettingRow>
        <If when={props.agent.capabilities.autoCompact}>
          <SettingRow title={t("context.autoCompact")} description={t("settings.agent.autoCompactHint")}>
            <Switch
              testID={`agent-${id()}-auto-compact`}
              label={t("context.autoCompact")}
              checked={config().autoCompact}
              disabled={!live()}
              onChange={(checked) => persist(saveAgentSettings(id(), { autoCompact: checked }))}
            />
          </SettingRow>
        </If>
        <SettingBlock>
          <Txt>{t("settings.agent.env")}</Txt>
          <Txt size="small" tone="3">
            {t("settings.agent.envHint")}
          </Txt>
          <EnvEditor agent={props.agent} />
        </SettingBlock>
        <SettingRow title={t("settings.agent.status")} description={statusHint(props.agent)}>
          <Button
            variant="outline"
            icon="refresh"
            label={t("settings.agent.checkNow")}
            disabled={!live() || checking()}
            onPress={checkAll}
            testID={`agent-${id()}-check`}
          />
        </SettingRow>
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
        <SettingRow title={t("settings.healthInterval")} description={t("settings.healthIntervalHint")}>
          <Select
            testID="setting-health-interval"
            label={t("settings.healthInterval")}
            value={String(settings().healthCheckMinutes)}
            disabled={source() !== "live"}
            options={[1, 5, 15, 30, 60].map((n) => ({ value: String(n), label: t("settings.minutes", { n }) }))}
            onChange={(value) => persist(saveMaintenance({ healthCheckMinutes: Number(value) }))}
          />
        </SettingRow>
        <SettingRow title={t("settings.checkAll")} description={t("settings.checkAllHint")}>
          <Button
            variant="outline"
            icon="refresh"
            label={t("settings.agent.checkNow")}
            disabled={source() !== "live" || checking()}
            onPress={checkAll}
            testID="agents-check-all"
          />
        </SettingRow>
      </SettingGroup>
    </View>
  );
}
