import { keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agents, saveProvider, type AgentKind, type AgentSettingsView } from "../../../store/client";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { Dialog } from "../../../ui/Dialog";
import { ListItem } from "../../../ui/ListItem";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { report } from "../../shell/feedback";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { ProviderLogin } from "./Login";
import { driverName, drivers, emptyRuntime, RuntimeFields, type RuntimeValues } from "./runtime";
import { ProviderStatus } from "./status";

type Stage = "driver" | "identity" | "runtime" | "authentication";
type Draft = { idOverride: string | null; name: string; runtime: RuntimeValues; env: AgentSettingsView["env"] };
const emptyDraft: Draft = { idOverride: null, name: "", runtime: emptyRuntime, env: [] };

export function AddProvider(props: { close: () => void; created: (id: string) => void }) {
  const stage = signal<Stage>("driver");
  const kind = signal<AgentKind>("claude");
  const drafts = signal<Partial<Record<AgentKind, Draft>>>({});
  const draft = () => drafts()[kind()] ?? emptyDraft;
  const updateDraft = (change: Partial<Draft>) => drafts.set({ ...drafts(), [kind()]: { ...draft(), ...change } });
  const saving = signal(false);
  const authenticating = signal(false);
  const close = () => { if (!saving()) props.close(); };
  keymap.bind("escape", close);
  const taken = (value: string) => drivers.some((driver) => driver === value && driver !== "acp") || agents().some(({ agentId }) => agentId === value);
  const suggestedId = () => {
    const driver = kind();
    const name = draft().name;
    const slug = name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 48);
    const base = slug && name !== driverName(driver) ? `${driver}_${slug}` : driver;
    if (!taken(base)) return base;
    for (let index = 2; ; index++) {
      const suffix = `_${index}`;
      const candidate = `${base.slice(0, 64 - suffix.length)}${suffix}`;
      if (!taken(candidate)) return candidate;
    }
  };
  const instanceId = () => draft().idOverride ?? suggestedId();
  const current = () => agents().find((agent) => agent.agentId === instanceId());
  const authenticated = () => current()?.health?.authStatus === "authenticated";
  const validId = () => /^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(instanceId()) && !taken(instanceId());
  const select = (driver: AgentKind) => {
    kind.set(driver);
    stage.set("identity");
  };
  const save = async () => {
    if (saving() || !validId()) return;
    saving.set(true);
    try {
      const { name, runtime, env } = draft();
      const id = instanceId();
      const result = await saveProvider("create", id, kind(), { ...runtime, displayName: name, env });
      if (!result.ok) {
        report(result);
        return;
      }
      updateDraft({ idOverride: id });
      props.created(id);
      stage.set("authentication");
    } finally {
      saving.set(false);
    }
  };
  const heading = () => {
    switch (stage()) {
      case "driver": return t("settings.provider.chooseDriver");
      case "identity": return t("settings.provider.identity");
      case "runtime": return t("settings.provider.runtime");
      case "authentication": return t("settings.provider.authentication");
    }
  };
  return (
    <Dialog open title={t("settings.provider.add")} closeLabel={t("common.close")} testID="provider-wizard" onOpen={() => {}}
      onOpenChange={(open) => { if (!open) close(); }}
      actions={
        <>
          <If when={stage() === "identity" || stage() === "runtime"}>
            <Button label={t("settings.back")} disabled={saving()} onPress={() => stage.set(stage() === "runtime" ? "identity" : "driver")} testID="provider-wizard-back" />
          </If>
          <If when={stage() === "identity"}>
            <Button label={t("settings.provider.continue")} variant="solid" disabled={!validId()} onPress={() => stage.set("runtime")} testID="provider-wizard-next" />
          </If>
          <If when={stage() === "runtime"}>
            <Button label={t("settings.provider.continue")} variant="solid" busy={saving()} disabled={(kind() === "acp" && !draft().runtime.binaryPath.trim()) || saving()}
              onPress={() => void save()} testID="provider-wizard-create" />
          </If>
          <If when={stage() === "authentication"}>
            <Button
              label={authenticated() ? t("settings.provider.finish") : t("settings.provider.skipAuth")}
              variant={authenticated() ? "solid" : "outline"} disabled={authenticating()}
              onPress={props.close} testID="provider-wizard-finish" />
          </If>
        </>
      }
    >
      <Txt size="title" weight="medium">{heading()}</Txt>
      <If when={stage() === "driver"}>
        <Each of={drivers}>
          {(driver) => (
            <ListItem label={driverName(driver())} leading={<AgentLogo kind={driver()} />} testID={`provider-driver-${driver()}`} onPress={() => select(driver())} />
          )}
        </Each>
      </If>
      <If when={stage() === "identity"}>
        <Txt>{t("settings.provider.displayName")}</Txt>
        <View class="flex-row">
          <TextField width="full" label={t("settings.provider.displayName")} placeholder={driverName(kind())} value={draft().name} onEdit={(name) => updateDraft({ name })} testID="provider-wizard-name" />
        </View>
        <Txt>{t("settings.provider.instanceId")}</Txt>
        <View class="flex-row">
          <TextField mono width="full" label={t("settings.provider.instanceId")} placeholder={kind()} value={instanceId()} onEdit={(idOverride) => updateDraft({ idOverride })} testID="provider-wizard-id" />
        </View>
        <Txt size="small" tone="3">{taken(instanceId()) ? t("settings.provider.idTaken") : t("settings.provider.idHint")}</Txt>
      </If>
      <If when={stage() === "runtime"}>
        <RuntimeFields draft kind={kind()} config={draft().runtime} id="provider-wizard"
          onChange={(field, value) => updateDraft({ runtime: { ...draft().runtime, [field]: value } })} />
        <Txt>{t("settings.agent.env")}</Txt>
        <EnvironmentEditor values={draft().env} save={(env) => updateDraft({ env })} />
      </If>
      <If when={stage() === "authentication"}>
        <If when={current()}>{(agent) => <ProviderStatus agent={agent()} detail />}</If>
        <ProviderLogin id={instanceId()} kind={kind()} onRunning={authenticating.set} />
      </If>
    </Dialog>
  );
}
