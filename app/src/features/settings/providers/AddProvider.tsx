import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { task, watch } from "../../../lib/reactive";
import { saveProvider } from "../../../store/settings";
import { agentsIn, hasPermission } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import type { AgentKind, RegistryAgentView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { ListItem } from "../../../ui/ListItem";
import { SettingBlock, SettingCard, SettingsHeader } from "../../../ui/Setting";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { failureText } from "../../../shared/failures";
import { report } from "../../../shared/feedback";
import { pressedSlot } from "../../../ui/failure";
import { accountHint, accountLabel, anotherAccountHome, defaultDraft, runtimeFor, suggestedId, type Draft } from "./draft";
import { DriverTiles, driverMissing, firstInstance, type BuiltIn } from "./DriverTiles";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { supportsLogin } from "./Login";
import { ProviderBreadcrumb } from "./ProviderBreadcrumb";
import { SettingsScope, settingsMachineChoice } from "../SettingsScope";
import { SettingDisclosure } from "../SettingDisclosure";
import { AcpRegistrySection } from "./registry/AcpRegistrySection";
import { configHomes, driverName, drivers, RuntimeFields } from "./runtime";
import { SetupCheck, type Created } from "./SetupCheck";
import { accountIdentity } from "./status";

type Stage = "choose" | "account" | "check";


function AccountOption(props: { label: string; detail: string; selected: boolean; onPress: () => void; testID: string }) {
  return (
    <ListItem card selected={props.selected} testID={props.testID} label={props.label}
      trailing={props.selected ? <Icon name="check" size={12} tone="1" /> : undefined}
      description={props.detail ? <Txt size="small" tone="3" lines={1}>{props.detail}</Txt> : undefined} onPress={props.onPress} />
  );
}

export function AddProvider(props: { inline?: boolean; begin: () => void; close: () => void; created: (id: string) => void }) {
  const stage = signal<Stage>("choose");
  const kind = signal<AgentKind>("claude");
  const registry = signal<RegistryAgentView | null>(null);
  const drafts = signal<Partial<Record<string, Draft>>>({});
  const draftKey = () => kind() === "acp" && registry() ? `registry:${registry()?.agentId}` : kind();
  const editingId = signal(false);
  const preparing = signal(false);
  const selected = computed(() => {
    const same = agentsIn(env()).filter((entry) => entry.kind === kind());
    const chosen = drafts()[draftKey()]?.accountId;
    if (chosen) return same.find((entry) => entry.agentId === chosen);
    return same.find((entry) => entry.health?.authStatus === "authenticated")
      ?? same.find((entry) => entry.available) ?? same[0];
  });
  const draft = () => drafts()[draftKey()] ?? defaultDraft(kind(), selected());
  const updateDraft = (change: Partial<Draft>) => drafts.set({ ...drafts(), [draftKey()]: { ...draft(), ...change } });
  const instance = signal<Created | null>(null);
  const attempted = signal<Created | null>(null);
  const taken = (value: string) => agentsIn(env()).some(({ agentId }) => agentId === value);
  const id = () => draft().idOverride ?? suggestedId(kind(), draft().name, taken);
  const error = () => {
    if (!/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(id())) return t("settings.provider.idHint");
    if (taken(id())) return t("settings.provider.idTaken");
    return "";
  };
  const commandMissing = () => kind() === "acp" && !registry() && !draft().runtime.binaryPath.trim();
  const readyToSave = () => hasPermission(env(), "providersManage") && !saving() && !error() && !!draft().name.trim() && !commandMissing();
  const finish = (created: Created) => {
    if (props.inline) props.begin();
    instance.set(created);
    attempted.set(null);
    stage.set("check");
  };
  const savedAttempt = () => {
    const pending = attempted();
    if (!pending || !hasPermission(env(), "providersManage")) return null;
    return agentsIn(env()).some((agent) => agent.agentId === pending.id && agent.kind === pending.kind && agent.name === pending.name) ? pending : null;
  };
  watch(savedAttempt, (saved) => {
    if (saved) finish(saved);
  });
  const create = task(async () => {
    const current = draft();
    const created = { id: id(), kind: kind(), name: current.name.trim() };
    const slot = pressedSlot();
    attempted.set(created);
    const result = await saveProvider("create", created.id, created.kind, {
      ...runtimeFor(created.id, created.kind, current), displayName: created.name, env: current.env,
    }, env(), created.kind === "acp" ? registry() ?? undefined : undefined);
    if (result.ok) finish(created);
    else if (!instance()) {
      if (result.code !== "disconnected") attempted.set(null);
      report(result, failureText, slot);
    }
  });
  const saving = create.busy;
  const save = async () => {
    if (readyToSave()) await create();
  };
  const select = (driver: AgentKind, agent: RegistryAgentView | null = null) => {
    if (props.inline) props.begin();
    kind.set(driver);
    registry.set(agent);
    editingId.set(false);
    attempted.set(null);
    if (!drafts()[draftKey()]) updateDraft({ ...defaultDraft(driver, selected()), name: agent?.name ?? driverName(driver) });
    stage.set("account");
    if (driver !== "acp" && !agentsIn(env()).some((entry) => entry.kind === driver)) void save();
  };
  const chooseAccount = (another: boolean) => {
    if (saving() || draft().another === another) return;
    const existing = defaultDraft(kind(), selected());
    updateDraft({
      another,
      env: another ? [] : existing.env,
      runtime: {
        ...draft().runtime,
        homeDir: anotherAccountHome(kind(), another, existing),
        shadowHomePath: another ? "" : existing.runtime.shadowHomePath,
      },
    });
  };
  const currentAccount = () => {
    const current = selected();
    if (!current) return "";
    return [accountIdentity(current),
      current.health?.configDir || configHomes[current.kind]?.[1]].filter(Boolean).join(" · ");
  };
  const alternate = () => accountLabel[kind()];
  const title = () => instance()?.name ?? (stage() === "choose" ? t("settings.provider.add") : registry()?.name ?? driverName(kind()));
  const missing = (driver: BuiltIn) => driverMissing(firstInstance(driver));
  const unknown = (driver: BuiltIn) => {
    const current = firstInstance(driver);
    return !missing(driver) && !current?.health?.installed;
  };
  return (
    <View testID="provider-wizard">
      <If when={props.inline && stage() === "choose"} else={
        <ProviderBreadcrumb title={title()} back={props.close} disabled={saving()}
          choose={stage() === "account" ? () => stage.set("choose") : undefined}
          machine={settingsMachineChoice() ? <SettingsScope bare machineTestID="providers-target" onMachineChange={props.close} /> : undefined} />
      }>
        <View class="mb-4">
          <SettingsHeader title={title()} titleTrailing={<SettingsScope machineTestID="providers-target" onMachineChange={props.close} />} />
        </View>
      </If>
      <If when={stage() === "choose"}>
        <View class="gap-5" testID="provider-choose">
          <DriverTiles title={desktopText("settings.provider.detected")} kinds={drivers.filter((driver) => firstInstance(driver)?.health?.installed && !missing(driver))} select={select} />
          <DriverTiles title={t("settings.provider.notInstalledGroup")} kinds={drivers.filter(missing)} select={select} />
          <DriverTiles title={t("settings.provider.localDrivers")} kinds={drivers.filter(unknown)} select={select} />
        </View>
      </If>
      <View classList={{ "mt-5": stage() === "choose" }}>
        <AcpRegistrySection active={stage() === "choose"} onPreparing={preparing.set}
          onRegistry={(agent) => select("acp", agent)} onCustom={() => select("acp")} />
      </View>
      <If when={stage() === "account"}>
        <View class="gap-4" testID="provider-account-form">
          <If when={selected() && kind() !== "acp"}>
            <View class="gap-2">
              <AccountOption testID="provider-account-same" selected={!draft().another}
                label={t("settings.provider.sameAccount", { name: selected()?.name ?? "" })}
                detail={currentAccount()} onPress={() => chooseAccount(false)} />
              <If when={alternate()}>
                {(label) => (
                  <AccountOption testID="provider-account-another" selected={draft().another} label={label()()}
                    detail={accountHint(kind())}
                    onPress={() => chooseAccount(true)} />
                )}
              </If>
            </View>
          </If>
          <View class="gap-1.5">
            <Txt>{t("settings.provider.name")}</Txt>
            <View class="flex-row">
              <TextField width="full" disabled={saving()} label={t("settings.provider.name")} placeholder={driverName(kind())}
                value={draft().name} onEdit={(name) => updateDraft({ name })} testID="provider-wizard-name" />
            </View>
            <View class="flex-row items-center gap-1.5">
              <Txt size="small" tone="3">{t("settings.provider.instanceId")}</Txt>
              <If when={editingId()} else={<Txt size="code" tone="3" testID="provider-instance-id">{id()}</Txt>}>
                <TextField mono width="full" autoFocus disabled={saving()} label={t("settings.provider.instanceId")}
                  placeholder={kind()} value={id()} onEdit={(idOverride) => updateDraft({ idOverride })} testID="provider-wizard-id" />
              </If>
              <IconButton icon={editingId() ? "check" : "rename"} label={t("settings.provider.editId")}
                disabled={saving()} onPress={() => editingId.update((value) => !value)} testID="provider-edit-id" />
            </View>
            <StatusLine reserve status={errorStatus(draft().name.trim() ? error() : t("settings.provider.nameRequired"))} />
          </View>
          <SettingCard>
          <SettingDisclosure title={t("settings.provider.advanced")}
            targeted={kind() === "acp" && !registry()} testID="provider-advanced">
            <SettingBlock>
              <View class="gap-3">
                <RuntimeFields draft kind={kind()} config={runtimeFor(id(), kind(), draft())} id="provider-wizard" disabled={saving()}
                  onChange={(field, value) => updateDraft({ runtime: { ...draft().runtime, [field]: value } })} />
                <StatusLine reserve={kind() === "acp" && !registry()} hint={commandMissing() ? t("settings.provider.commandRequired") : undefined} />
                <Txt>{t("settings.agent.env")}</Txt>
                <EnvironmentEditor values={draft().env} disabled={saving()} save={(env) => updateDraft({ env })} />
              </View>
            </SettingBlock>
          </SettingDisclosure>
          </SettingCard>
          <View class="flex-row justify-end gap-2">
            <Button label={t("settings.back")} disabled={saving()} onPress={() => stage.set("choose")} testID="provider-wizard-back" />
            <Button label={draft().another && supportsLogin(kind()) ? t("settings.provider.addAndSignIn") : t("settings.model.add")} variant="solid"
              busy={saving()} disabled={!readyToSave()} onPress={() => void save()} testID="provider-wizard-create" />
          </View>
        </View>
      </If>
      <If when={stage() === "check" ? instance() : null}>
        {(created) => <SetupCheck instance={created()} done={() => props.created(created().id)} />}
      </If>
    </View>
  );
}
