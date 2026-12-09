import { openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { agentOf, agentsIn, isOnline } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import type { AgentKind, AgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Glyph } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { ListItem } from "../../../ui/ListItem";
import { Txt } from "../../../ui/Txt";
import { driverName, drivers } from "./runtime";
import { providerChecking, providerPlan, providerVersion } from "./status";

export type BuiltIn = typeof drivers[number];

const installGuides: Record<BuiltIn, string> = {
  claude: "https://code.claude.com/docs/en/overview",
  codex: "https://learn.chatgpt.com/docs/cli",
  agy: "https://antigravity.google/docs/cli/tutorial",
  dsh: "https://github.com/DeepSeek-ai/deepseek-harness",
  pi: "https://docs.pi.dev/latest/quickstart",
  opencode: "https://www.open-code.ai/en/docs",
};

export function firstInstance(kind: AgentKind): AgentView | undefined {
  const agent = agentOf(kind, env());
  return agent?.kind === kind ? agent : undefined;
}

export function driverMissing(agent: AgentView | undefined): boolean {
  return !!agent?.checkedAt && !agent.health?.installed && !providerChecking(agent);
}

function tileCaption(kind: BuiltIn, current: AgentView | undefined): string {
  if (!current) return "";
  if (providerChecking(current)) return t("settings.provider.checkingInstall");
  if (current.health?.authStatus === "authenticated") {
    return providerPlan(current)
      ? t("settings.provider.statusWithLabel", { account: t("settings.provider.authenticated"), label: providerPlan(current) })
      : t("settings.provider.authenticated");
  }
  if (kind === "agy" && current.health?.installed) return providerPlan(current) || t("settings.provider.googleAccount");
  if (current.health?.installed) return current.version
    ? t("settings.provider.installedVersion", { version: providerVersion(current.version) })
    : t("settings.provider.installed");
  return current.checkedAt ? t("settings.provider.needsBinary", { binary: kind }) : "";
}

function DriverTile(props: { kind: BuiltIn; select: (kind: BuiltIn) => void }) {
  const agent = () => firstInstance(props.kind);
  const count = () => agentsIn(env()).filter((entry) => entry.kind === props.kind).length;
  const checking = () => {
    const current = agent();
    return current !== undefined && providerChecking(current);
  };
  const caption = () => tileCaption(props.kind, agent());
  const trailing = () => {
    if (driverMissing(agent())) return <IconButton icon="external" size={24} label={t("settings.provider.installGuide")} onPress={() => void openUrl(installGuides[props.kind])} />;
    return count() ? <Txt size="small" tone="4">{t("settings.provider.addedCount", { n: count() })}</Txt> : undefined;
  };
  return (
    <View class="min-w-0 flex-1 rounded-(--radius-card) bg-surface-1 p-1">
      <ListItem testID={`provider-driver-${props.kind}`} label={driverName(props.kind)}
        leading={<AgentLogo kind={props.kind} size={18} />}
        description={caption() ? (
          <View class="flex-row items-center gap-1">
            <If when={checking()}><Glyph kind="spin" /></If>
            <Txt size="small" tone="3" shrink lines={1}>{caption()}</Txt>
          </View>
        ) : undefined}
        trailing={trailing()}
        disabled={!isOnline(env())} onPress={() => props.select(props.kind)} />
    </View>
  );
}

export function DriverTiles(props: { title: string; kinds: BuiltIn[]; select: (kind: BuiltIn) => void }) {
  const pairs = () => props.kinds.reduce<BuiltIn[][]>((rows, kind, index) => {
    if (index % 2 === 0) rows.push([kind]);
    else rows.at(-1)?.push(kind);
    return rows;
  }, []);
  return (
    <If when={props.kinds.length}>
      <View class="gap-2">
        <View class="px-3"><Txt size="small" tone="3">{props.title}</Txt></View>
        <Each of={pairs()} key={(pair) => pair.join(":")}>
          {(pair) => (
            <View class="flex-row gap-2">
              <Each of={pair()}>{(kind) => <DriverTile kind={kind()} select={props.select} />}</Each>
              <If when={pair().length === 1}><View class="flex-1" /></If>
            </View>
          )}
        </Each>
      </View>
    </If>
  );
}
