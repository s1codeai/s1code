import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../../i18n/format";
import { watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { confirmAndRun } from "../../../shared/confirm";
import { persist } from "../../../shared/feedback";
import { machineName } from "../../../shared/names";
import { environmentOf, hasPermission, projectKey, remoteEnvironments, workspacesIn } from "../../../store/session";
import { agentSettings, refreshProvider, removeProvider, saveProvider } from "../../../store/settings";
import { setProjectAgent } from "../../../store/threads";
import type { AgentSettingsView, AgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { InlineInput } from "../../../ui/InlineInput";
import { Menu, MenuItem } from "../../../ui/Menu";
import { AddRow, RowEnd, SettingBlock, SettingGroup, SettingRow } from "../../../ui/Setting";
import { errorStatus, warningStatus } from "../../../ui/Status";
import { Txt } from "../../../ui/Txt";
import { settingsTarget as env } from "../../environments/target";
import { startProjectIn } from "../../newthread/actions";
import { AgentUpdates } from "../../updates/SettingsUpdates";
import { LimitMeters } from "../../usage/LimitMeters";
import { openSubpage } from "../navigation";
import { LinkRow, Row, settingText, SwitchRow, Target } from "../rows";
import { SubpageHeader } from "../SubpageHeader";
import { accountsOf, sameAccountAs, unusedName } from "./accounts";
import { API_KEY, takesApiKey } from "./apiKey";
import { commandRows } from "./CommandPage";
import { supportsLogin } from "./Login";
import { ProviderDefaults, ProviderModelList, providerModelRows } from "./Models";
import { driverName } from "./runtime";
import { forProvider, locateAgent } from "./selection";
import { agentSetup, browserSignIn, InstallButton, SetupPanel } from "./Setup";
import { accountProblem, accountTitle, checkedLabel, knownAccount, missing, notInstalled, providerPlan, providerVersion, signedOut } from "./status";

function pageRows(agent: AgentView) {
  return {
    account: forProvider(agent, settingText("settings.provider.account", {
      label: agent.name, aliases: ["settings.provider.switchAccount", "settings.provider.signIn", "settings.agents.rename"],
    })),
    enabled: forProvider(agent, settingText("settings.agents.use")),
    projects: forProvider(agent, settingText("settings.agents.projects")),
    command: forProvider(agent, settingText("settings.agents.command")),
    check: forProvider(agent, settingText("settings.agent.checkNow")),
    remove: forProvider(agent, settingText("settings.agents.remove")),
  };
}

export function accountRows(agent: AgentView) {
  const { projects, remove, ...rows } = pageRows(agent);
  const command = commandRows(agent);
  return [
    ...Object.values(rows),
    ...(workspacesIn(env()).length ? [projects] : []),
    ...(agent.removable ? [remove] : []),
    ...Object.values(command.runtime),
    ...(agent.capabilities.autoCompact ? [command.autoCompact] : []),
    command.env,
    ...providerModelRows(agent),
  ];
}

type Action = "install" | "signIn" | "new";

function AccountGroup(props: { agent: AgentView; action?: Action; writable: boolean; save: (change: Partial<AgentSettingsView>) => void }) {
  const id = () => props.agent.agentId;
  const entries = () => pageRows(props.agent);
  const setup = agentSetup(() => ({ envId: env(), agentId: id() }));
  const signIn = () => void (browserSignIn(props.agent.kind) ? setup.runAuth() : setup.runTerminal());
  const canSignIn = () => props.agent.enabled && !!props.agent.health?.installed && supportsLogin(props.agent.kind);
  const known = () => props.agent.health?.authStatus === "authenticated";
  const repeated = () => props.action === "new" ? sameAccountAs(props.agent, env()) : undefined;
  let started = false;
  watch(() => props.action !== undefined && canSignIn() && signedOut(props.agent), (ready) => {
    if (!ready || started) return;
    started = true;
    signIn();
  });
  if (props.action === "install" && notInstalled(props.agent, env())) void setup.runInstall();
  const hint = () => {
    if (notInstalled(props.agent, env())) return t("settings.status.missing");
    if (props.agent.kind === "dsh" && !known()) return t("settings.provider.deepSeekAuth");
    if (props.agent.kind === "acp" && !known()) return t("settings.provider.externalAuth");
    const health = props.agent.health;
    if (health?.email) return health.email;
    const account = known() && !providerPlan(props.agent) ? knownAccount(props.agent) : "";
    return [account, health?.configDir].filter(Boolean).join(" · ") || undefined;
  };
  return (
    <SettingGroup>
      <If when={repeated()}>
        {(other) => (
          <SettingRow title={t("settings.agents.sameAccount", { name: other().name })} status={warningStatus(t("settings.agents.sameAccountHint"))} testID="provider-same-account">
            <Button variant="outline" label={t("settings.agents.tryAgain")} disabled={setup.busy()} busy={setup.starting() === "signIn"} onPress={signIn} testID="provider-sign-in-again" />
          </SettingRow>
        )}
      </If>
      <Target entry={entries().account}>
        <SettingRow
          testID="provider-account"
          title={accountTitle(props.agent)}
          status={errorStatus(setup.failure()) ?? setup.progress() ?? accountProblem(props.agent, env())}
          description={hint()}
        >
          <If when={setup.busy()} else={
            <>
              <If when={missing(props.agent)}>
                <If when={notInstalled(props.agent, env())}>
                  <InstallButton agent={props.agent} variant="outline" disabled={!props.writable} busy={setup.starting() === "install"} testID="provider-install" onPress={() => void setup.runInstall()} />
                </If>
                <Button variant="outline" label={t("settings.provider.locate")} disabled={!props.writable} onPress={() => locateAgent(id(), env())} testID="provider-locate" />
              </If>
              <If when={canSignIn() && signedOut(props.agent) && takesApiKey(props.agent.kind)}>
                <Button variant="outline" label={t("welcome.link.apiKey")} disabled={!props.writable} busy={setup.starting() === "key"} onPress={() => void setup.runAuth(API_KEY)} testID="provider-use-key" />
              </If>
              <If when={props.agent.available && hasPermission(env(), "operate") && workspacesIn(env()).length === 0}>
                <Button variant="solid" label={t("new.addProject")} onPress={() => startProjectIn(env())} testID="provider-add-project" />
              </If>
              <If when={canSignIn()}>
                <Button variant="outline" label={known() ? t("settings.provider.switchAccount") : t("settings.provider.signIn")} labels={[t("settings.provider.switchAccount"), t("settings.provider.signIn")]} disabled={!props.writable}
                  busy={setup.starting() === "signIn"} onPress={signIn} testID="provider-sign-in" />
              </If>
            </>
          }>
            <RowEnd><Button label={setup.cancelLabel()} labels={[t("common.close"), t("common.cancel")]} onPress={setup.cancel} testID="provider-sign-in-cancel" /></RowEnd>
          </If>
        </SettingRow>
      </Target>
      <If when={setup.auth() || setup.terminal()}>
        <SettingBlock><SetupPanel envId={env()} agent={props.agent} setup={setup} testID="provider" /></SettingBlock>
      </If>
      <SwitchRow entry={entries().enabled} title={accountsOf(props.agent, env()).length > 1 ? undefined : t("settings.agents.useOnly")}
        testID={`provider-enabled-${id()}`} label={t("settings.agent.enabled", { agent: props.agent.name })}
        checked={props.agent.enabled} disabled={!props.writable}
        save={(enabled) => saveProvider("patch", id(), props.agent.kind, { enabled }, env())} />
    </SettingGroup>
  );
}

function ProjectsGroup(props: { agent: AgentView }) {
  const operable = () => hasPermission(env(), "operate");
  const all = computed(() => workspacesIn(env()));
  const mine = () => all().filter((project) => project.defaultAgentId === props.agent.agentId);
  const rest = () => all().filter((project) => project.defaultAgentId !== props.agent.agentId);
  return (
    <If when={all().length > 0}>
      <Target entry={pageRows(props.agent).projects}>
        <SettingGroup label={t("settings.agents.projects")} testID="provider-projects">
          <Each of={mine()} key={projectKey}>
            {(project) => (
              <SettingRow dense title={project().name} leading={<Icon name="folder" size={16} tone="3" />} testID={`provider-project-${project().projectId}`}>
                <RowEnd>
                  <IconButton icon="close" label={t("settings.agents.stopInProject", { project: project().name })} disabled={!operable()}
                    onPress={() => persist(setProjectAgent(project(), ""))} />
                </RowEnd>
              </SettingRow>
            )}
          </Each>
          <Menu label={t("settings.agents.chooseProject")} trigger={
            <AddRow label={t("settings.agents.chooseProject")} disabled={!operable() || !rest().length} testID="provider-project-add" />
          }>
            <Each of={rest()} key={projectKey}>
              {(project) => <MenuItem icon="folder" label={project().name} testID={`provider-project-add-${project().projectId}`}
                onSelect={() => persist(setProjectAgent(project(), props.agent.agentId))} />}
            </Each>
          </Menu>
        </SettingGroup>
      </Target>
    </If>
  );
}

function SetupGroup(props: { agent: AgentView; writable: boolean }) {
  const now = signal(Date.now());
  pending().every(30_000, () => now.set(Date.now()));
  const id = () => props.agent.agentId;
  const entries = () => pageRows(props.agent);
  const custom = () => {
    const config = agentSettings(id(), env());
    return !!(config.binaryPath || config.homeDir || config.shadowHomePath || config.launchArgs || config.env.length);
  };
  const remove = () => confirmAndRun({
    title: t("settings.agents.remove"),
    target: { icon: "terminal", name: props.agent.name },
    body: t("settings.agents.removeBody"),
    action: t("settings.agents.removeAction"),
    destructive: true,
    atOnce: true,
  }, () => {
    const removed = removeProvider(id(), env());
    openSubpage(null);
    return removed;
  });
  return (
    <SettingGroup label={t("settings.agents.setup")}>
      <LinkRow entry={entries().command} testID="provider-command" detail={custom() ? t("settings.agents.customized") : t("settings.agents.automatic")}
        onPress={() => openSubpage({ kind: "agentCommand", id: id() })} />
      <Row entry={entries().check} title={props.agent.checkedAt ? checkedLabel(props.agent.checkedAt, now()) : t("settings.agents.notChecked")}>
        <Button variant="outline" label={t("settings.agent.checkNow")} busy={props.agent.probePending}
          disabled={!props.writable || !props.agent.enabled || props.agent.probePending} onPress={() => persist(refreshProvider(id(), env()))} testID="provider-check-now" />
      </Row>
      <If when={props.agent.removable}>
        <Row entry={entries().remove} description={t("settings.agents.removeHint")}>
          <Button variant="outline" label={t("settings.agents.removeAction")} disabled={!props.writable} onPress={() => void remove()} testID="provider-remove" />
        </Row>
      </If>
    </SettingGroup>
  );
}

export function AccountPage(props: { agent: AgentView; action?: Action }) {
  const now = signal(Date.now());
  const renaming = signal(false);
  const writable = () => hasPermission(env(), "providersManage");
  pending().every(30_000, () => now.set(Date.now()));
  const save = (change: Partial<AgentSettingsView>) => persist(saveProvider("patch", props.agent.agentId, props.agent.kind, change, env()));
  const settled = () => props.action === "new" && props.agent.health?.authStatus === "authenticated" && !sameAccountAs(props.agent, env());
  watch(settled, (ready) => {
    if (!ready) return;
    const plan = providerPlan(props.agent, true);
    if (plan) save({ displayName: unusedName(props.agent.kind, plan, env(), props.agent.agentId) });
    openSubpage({ kind: "agent", id: props.agent.agentId });
    renaming.set(true);
  });
  const finishRename = (value: string | null) => {
    renaming.set(false);
    const name = value?.trim();
    if (name && name !== props.agent.name) save({ displayName: name });
  };
  const about = () => {
    const version = props.agent.version && providerVersion(props.agent.version);
    const driver = props.agent.name === driverName(props.agent.kind) ? "" : driverName(props.agent.kind);
    const machine = remoteEnvironments().length > 0 ? machineName(environmentOf(env())) : "";
    return joinDots([[driver, version].filter(Boolean).join(" "), machine].filter(Boolean));
  };
  return (
    <View testID={`provider-detail-${props.agent.agentId}`}>
      <SubpageHeader
        parent={t("settings.page.agents")}
        title={props.agent.name}
        lead={<AgentLogo kind={props.agent.kind} size={18} />}
        editor={renaming() ? (
          <InlineInput testID="provider-display-name" value={props.agent.name} label={t("settings.agents.rename")} onDone={finishRename} />
        ) : undefined}
        titleTrailing={<If when={about()}>{(text) => <Txt tone="3" lines={1} shrink>{text()}</Txt>}</If>}
        trailing={<Button variant="outline" label={t("settings.agents.rename")} disabled={!writable()} onPress={() => renaming.set(true)} testID="provider-rename" />}
      />
      <AccountGroup agent={props.agent} action={props.action} writable={writable()} save={save} />
      <AgentUpdates only={{ envId: env(), agentId: props.agent.agentId }} />
      <If when={props.agent.limits?.windows.length}>
        <SettingGroup label={t("settings.agents.limits")} testID="provider-limits">
          <SettingBlock><LimitMeters agent={props.agent} now={now()} testID={`provider-limit-${props.agent.agentId}`} /></SettingBlock>
        </SettingGroup>
      </If>
      <ProviderDefaults agent={props.agent} />
      <ProjectsGroup agent={props.agent} />
      <SetupGroup agent={props.agent} writable={writable()} />
      <ProviderModelList agent={props.agent} />
    </View>
  );
}
