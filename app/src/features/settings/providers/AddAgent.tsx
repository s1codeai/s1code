import { openUrl, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { task, watch } from "../../../lib/reactive";
import type { SettingsSubpage } from "../../../shared/dialogs";
import { failureText } from "../../../shared/failures";
import { report } from "../../../shared/feedback";
import { agentOf, agentsIn, hasPermission } from "../../../store/session";
import { saveProvider } from "../../../store/settings";
import type { AgentKind, AgentView, RegistryAgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingGroup, SettingRow, RowArrow } from "../../../ui/Setting";
import { FailureMark, failureSlot, pressedSlot, pressing } from "../../../ui/failure";
import { Spinner } from "../../../ui/motion";
import { StatusLine } from "../../../ui/Status";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { settingsTarget as env } from "../../environments/target";
import { openSubpage } from "../navigation";
import { SettingsScope } from "../SettingsScope";
import { SubpageHeader } from "../SubpageHeader";
import { unusedName } from "./accounts";
import { runtimeFor, sameSetup, separateHint, separateLabel, separateSetup, suggestedId, takesApiKey, type Draft } from "./draft";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { supportsLogin } from "./Login";
import { AcpRegistrySection } from "./registry/AcpRegistrySection";
import { driverName, drivers, RuntimeFields, type BuiltIn } from "./runtime";
import { installGuides } from "./Setup";
import { accountIdentity, missing } from "./status";

const accountsIn = (kind: AgentKind) => agentsIn(env()).filter((agent) => agent.kind === kind);

function firstAccount(kind: AgentKind): AgentView | undefined {
  const all = accountsIn(kind);
  return all.find((agent) => agent.health?.authStatus === "authenticated") ?? all.find((agent) => agent.available) ?? all[0];
}

function useCreation() {
  const waiting = signal<{ id: string; next: (id: string) => SettingsSubpage } | null>(null);
  watch(() => {
    const made = waiting();
    return made && agentOf(made.id, env()) ? made : null;
  }, (made) => {
    if (made) openSubpage(made.next(made.id));
  });
  const chosen = signal<string | null>(null);
  const create = task(async (choice: string, kind: AgentKind, draft: Draft, next: (id: string) => SettingsSubpage, registry?: RegistryAgentView) => {
    if (waiting()) return;
    const slot = pressedSlot();
    const id = suggestedId(kind, draft.name, (value) => agentsIn(env()).some(({ agentId }) => agentId === value));
    chosen.set(choice);
    waiting.set({ id, next });
    const result = await saveProvider("create", id, kind, { ...runtimeFor(id, kind, draft), displayName: draft.name, env: draft.env }, env(), registry);
    if (result.ok || result.code === "disconnected") return;
    waiting.set(null);
    report(result, failureText, slot);
  });
  const busy = () => create.busy() || waiting() !== null;
  return { create, busy, making: (choice: string) => busy() && chosen() === choice };
}

type Creation = ReturnType<typeof useCreation>;

const openAccount = (id: string): SettingsSubpage => ({ kind: "agent", id });
const signInFirst = (id: string): SettingsSubpage => ({ kind: "agent", id, action: "new" });
const openCommand = (id: string): SettingsSubpage => ({ kind: "agentCommand", id });

function Choice(props: { title: string; hint?: string; leading?: JSX.Element; testID: string; disabled?: boolean; busy?: boolean; onPress: () => void; children?: JSX.Element }) {
  const slot = failureSlot();
  return (
    <SettingRow title={props.title} description={props.hint} leading={props.leading} testID={props.testID} disabled={props.disabled}
      onPress={() => pressing(slot, () => props.onPress())}>
      {props.children}
      <FailureMark slot={slot} />
      <If when={props.busy} else={<RowArrow />}><Spinner size={16} testID={`${props.testID}-busy`} /></If>
    </SettingRow>
  );
}

function ChooseAgent(props: { creation: Creation; writable: boolean }) {
  const preparing = signal(false);
  const lost = (kind: BuiltIn) => {
    const agent = firstAccount(kind);
    return !agent || missing(agent);
  };
  const present = () => drivers.filter((kind) => !lost(kind));
  const absent = () => drivers.filter(lost);
  const held = () => {
    const count = (kind: BuiltIn) => accountsIn(kind).length;
    return (kind: BuiltIn) => {
      const agent = firstAccount(kind);
      return count(kind) > 1 ? tn("settings.agents.accounts", count(kind)) : agent && accountIdentity(agent);
    };
  };
  const openAbsent = (kind: BuiltIn) => {
    const agent = firstAccount(kind);
    if (agent) openSubpage(openAccount(agent.agentId));
    else void props.creation.create(kind, kind, sameSetup(driverName(kind), undefined, env()), openAccount);
  };
  const fromRegistry = (agent: RegistryAgentView) => props.creation.create(agent.agentId, "acp", sameSetup(agent.name, undefined, env()), openAccount, agent);
  return (
    <View testID="provider-choose">
      <SubpageHeader parent={t("settings.page.agents")} title={t("settings.agents.add")} disabled={preparing()}
        trailing={<SettingsScope machineTestID="providers-target" />} />
      <If when={present().length > 0}>
        <SettingGroup label={t("settings.agents.another")}>
          <Each of={present()} key={(kind) => kind}>
            {(kind) => (
              <Choice title={driverName(kind())} hint={held()(kind())} leading={<AgentLogo kind={kind()} size={18} />} disabled={!props.writable}
                testID={`provider-driver-${kind()}`} onPress={() => openSubpage({ kind: "addAgent", driver: kind() })} />
            )}
          </Each>
        </SettingGroup>
      </If>
      <If when={absent().length > 0}>
        <SettingGroup label={t("settings.agents.notInstalled")}>
          <Each of={absent()} key={(kind) => kind}>
            {(kind) => (
              <Choice title={driverName(kind())} leading={<AgentLogo kind={kind()} size={18} />} disabled={!props.writable} busy={props.creation.making(kind())}
                testID={`provider-driver-${kind()}`} onPress={() => openAbsent(kind())}>
                <IconButton icon="external" label={t("settings.provider.installGuide")} onPress={() => void openUrl(installGuides[kind()])} />
              </Choice>
            )}
          </Each>
        </SettingGroup>
      </If>
      <View class="pt-6">
        <AcpRegistrySection active onPreparing={preparing.set} onRegistry={fromRegistry} onCustom={() => openSubpage({ kind: "addAgent", driver: "acp" })} />
      </View>
    </View>
  );
}

function AddAccount(props: { kind: BuiltIn; creation: Creation; writable: boolean }) {
  const existing = () => firstAccount(props.kind);
  const name = () => unusedName(props.kind, driverName(props.kind), env());
  const making = props.creation.making;
  const separate = (choice: string, next: (id: string) => SettingsSubpage) =>
    void props.creation.create(choice, props.kind, separateSetup(name(), existing(), env()), next);
  return (
    <View testID="provider-account-form">
      <SubpageHeader parent={t("settings.agents.add")} title={driverName(props.kind)} lead={<AgentLogo kind={props.kind} size={18} />} disabled={props.creation.busy()} />
      <SettingGroup label={t("settings.agents.whatToAdd")}>
        <If when={separateLabel[props.kind]}>
          {(label) => <Choice title={label()()} hint={separateHint[props.kind]?.()} testID="provider-account-another" disabled={!props.writable} busy={making("another")}
            onPress={() => separate("another", supportsLogin(props.kind) ? signInFirst : openCommand)} />}
        </If>
        <If when={takesApiKey(props.kind)}>
          <Choice title={t("settings.agents.apiKey")} hint={t("settings.agents.apiKeyHint")} testID="provider-account-key" disabled={!props.writable} busy={making("key")}
            onPress={() => separate("key", openCommand)} />
        </If>
        <Choice title={t("settings.agents.sameSignIn")} hint={t("settings.agents.sameSignInHint", { name: existing()?.name ?? driverName(props.kind) })}
          testID="provider-account-same" disabled={!props.writable} busy={making("same")}
          onPress={() => void props.creation.create("same", props.kind, sameSetup(name(), existing(), env()), openCommand)} />
      </SettingGroup>
    </View>
  );
}

function CustomCommand(props: { creation: Creation; writable: boolean }) {
  const draft = signal<Draft>(sameSetup("", undefined, env()));
  const change = (next: Partial<Draft>) => draft.set({ ...draft(), ...next });
  const lacking = () => {
    if (!draft().name.trim()) return t("settings.provider.nameRequired");
    return draft().runtime.binaryPath.trim() ? undefined : t("settings.provider.commandRequired");
  };
  const busy = () => props.creation.busy();
  return (
    <View testID="provider-custom-form">
      <SubpageHeader parent={t("settings.agents.add")} title={t("settings.agents.ownCommand")} lead={<AgentLogo kind="acp" size={18} />} disabled={busy()} />
      <SettingGroup>
        <SettingBlock>
          <View class="gap-3">
            <View class="gap-1.5">
              <Txt>{t("settings.provider.name")}</Txt>
              <View class="flex-row">
                <TextField width="full" autoFocus disabled={busy()} label={t("settings.provider.name")} placeholder={driverName("acp")}
                  value={draft().name} onEdit={(name) => change({ name })} testID="provider-wizard-name" />
              </View>
            </View>
            <RuntimeFields draft kind="acp" config={draft().runtime} id="provider-wizard" disabled={busy()}
              onChange={(field, value) => change({ runtime: { ...draft().runtime, [field]: value } })} />
          </View>
        </SettingBlock>
      </SettingGroup>
      <SettingGroup label={t("settings.agent.env")}>
        <SettingBlock><EnvironmentEditor values={draft().env} disabled={busy()} save={(values) => change({ env: values })} /></SettingBlock>
      </SettingGroup>
      <View class="flex-row items-center justify-end gap-3 pt-4">
        <StatusLine reserve hint={lacking()} />
        <Button label={t("settings.model.add")} variant="solid" busy={busy()} disabled={busy() || !props.writable || !!lacking()} testID="provider-wizard-create"
          onPress={() => void props.creation.create("own", "acp", { ...draft(), name: draft().name.trim() }, openAccount)} />
      </View>
    </View>
  );
}

export function AddAgentPage(props: { driver?: AgentKind }) {
  const creation = useCreation();
  const writable = () => hasPermission(env(), "providersManage");
  const builtIn = () => drivers.find((kind) => kind === props.driver);
  return (
    <View testID="provider-wizard">
      <If when={props.driver === "acp"} else={
        <If when={builtIn()} else={<ChooseAgent creation={creation} writable={writable()} />}>
          {(kind) => <AddAccount kind={kind()} creation={creation} writable={writable()} />}
        </If>
      }>
        <CustomCommand creation={creation} writable={writable()} />
      </If>
    </View>
  );
}
