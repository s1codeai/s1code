import { View } from "nsh";
import { t } from "nsh/i18n";
import type { AgentKind, AgentSettingsView } from "../../../store/types";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { settingText, Target, type SettingEntry } from "../rows";

export const drivers = ["claude", "codex", "agy", "grok", "dsh", "pi", "opencode"] as const;
export type BuiltIn = typeof drivers[number];

export function driverName(kind: AgentKind): string {
  switch (kind) {
    case "claude": return "Claude Code";
    case "codex": return "Codex";
    case "agy": return "Gemini";
    case "grok": return "Grok Build";
    case "dsh": return "DeepSeek Harness";
    case "pi": return "pi";
    case "opencode": return "OpenCode";
    case "acp": return t("settings.provider.customAcp");
    case "fake": return "Fake Agent";
  }
}

const brands: Record<AgentKind, string> = {
  claude: "Claude",
  codex: "Codex",
  agy: "Gemini",
  grok: "Grok",
  dsh: "DeepSeek",
  pi: "pi",
  opencode: "OpenCode",
  acp: "ACP",
  fake: "Fake",
};

export const agentBrand = (agent: { kind: AgentKind; name: string }): string =>
  agent.name === driverName(agent.kind) ? brands[agent.kind] : agent.name;

export const configHomes: Partial<Record<AgentKind, [string, string]>> = {
  claude: ["CLAUDE_CONFIG_DIR", "~/.claude"],
  codex: ["CODEX_HOME", "~/.codex"],
  grok: ["GROK_HOME", "~/.grok"],
  dsh: ["DSH_HOME", "~/.dsh"],
  pi: ["PI_CODING_AGENT_DIR", "~/.pi/agent"],
  opencode: ["XDG_DATA_HOME", "~/.local/share"],
};
const shadowHome = "~/.codex-s1/work";

export type RuntimeEntries = Partial<Record<keyof RuntimeValues, SettingEntry>>;

export function runtimeEntries(kind: AgentKind): RuntimeEntries {
  const home = configHomes[kind];
  return {
    binaryPath: kind === "acp" ? settingText("settings.provider.command") : settingText("settings.agent.executable"),
    ...(home ? { homeDir: settingText("settings.agent.configDir", { label: t("settings.provider.home", { variable: home[0] }), keywords: [home[0]] }) } : {}),
    ...(kind === "codex" ? { shadowHomePath: settingText("settings.provider.shadowHome") } : {}),
    launchArgs: settingText("settings.agent.launchArgs"),
  };
}

type RuntimeProps = {
  kind: AgentKind;
  config: RuntimeValues;
  onChange: (field: keyof RuntimeValues, value: string) => void;
  draft?: boolean;
  disabled?: boolean;
  id: string;
  entries?: RuntimeEntries;
};

function RuntimeField(props: RuntimeProps & { field: keyof RuntimeValues; label: string; placeholder: string; hint?: string }) {
  const input = () => (
    <View class="gap-1.5">
      <Txt>{props.label}</Txt>
      <If when={props.hint}>{(detail) => <Txt size="small" tone="3">{detail()}</Txt>}</If>
      <View class="flex-row">
        <TextField
          mono
          width="full"
          label={props.label}
          placeholder={props.placeholder}
          value={props.config[props.field]}
          disabled={props.disabled}
          testID={`${props.id}-${props.field}`}
          onCommit={props.draft ? undefined : (value) => props.onChange(props.field, value)}
          onEdit={props.draft ? (value) => props.onChange(props.field, value) : undefined}
        />
      </View>
    </View>
  );
  return (
    <If when={props.entries?.[props.field]} else={input()}>
      {(entry) => <Target entry={entry()}>{input()}</Target>}
    </If>
  );
}

export function RuntimeFields(props: RuntimeProps) {
  return (
    <View class="gap-3">
      <RuntimeField {...props} field="binaryPath" placeholder={props.kind === "acp" ? "" : props.kind}
        label={props.kind === "acp" ? t("settings.provider.command") : t("settings.agent.executable")} />
      <If when={configHomes[props.kind]}>
        {(home) => <RuntimeField {...props} field="homeDir" label={t("settings.provider.home", { variable: home()[0] })} placeholder={home()[1]} />}
      </If>
      <If when={props.kind === "codex"}>
        <RuntimeField {...props} field="shadowHomePath" label={t("settings.provider.shadowHome")} placeholder={shadowHome}
          hint={t("settings.provider.shadowHomeHint")} />
      </If>
      <RuntimeField {...props} field="launchArgs" label={t("settings.agent.launchArgs")}
        placeholder={props.kind === "codex" ? "-c model_verbosity=low" : ""} hint={t("settings.agent.launchArgsHint")} />
    </View>
  );
}

export type RuntimeValues = Pick<AgentSettingsView, "binaryPath" | "homeDir" | "shadowHomePath" | "launchArgs">;
export const emptyRuntime: RuntimeValues = { binaryPath: "", homeDir: "", shadowHomePath: "", launchArgs: "" };
