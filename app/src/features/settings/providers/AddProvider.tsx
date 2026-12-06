import { computed, effect, openUrl, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { agentSettings, refreshProvider, saveProvider } from "../../../store/settings";
import { agents, localEnvironment } from "../../../store/session";
import { startNewThread } from "../../../store/selection";
import type { AgentKind, AgentSettingsView, AgentView, RegistryAgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { ListItem } from "../../../ui/ListItem";
import { SettingBlock, SettingCard } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist, report } from "../../../shared/feedback";
import { closeSettings } from "../navigation";
import { ProviderDefaults } from "../pages/Models";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { ProviderLogin, supportsLogin } from "./Login";
import { ProviderBreadcrumb } from "./ProviderBreadcrumb";
import { ProviderDisclosure } from "./ProviderDisclosure";
import { AcpRegistrySection } from "./registry/AcpRegistrySection";
import { configHomes, driverName, drivers, emptyRuntime, RuntimeFields, type RuntimeValues } from "./runtime";
import { accountIdentity, providerChecking, providerPlan, providerSummary, providerVersion } from "./status";

type BuiltIn = typeof drivers[number];
type Stage = "choose" | "account" | "check";
type Draft = { accountId: string | null; idOverride: string | null; name: string; another: boolean; runtime: RuntimeValues; env: AgentSettingsView["env"] };
type Created = { id: string; kind: AgentKind; name: string };

const installGuides: Record<BuiltIn, string> = {
  claude: "https://code.claude.com/docs/en/overview",
  codex: "https://learn.chatgpt.com/docs/cli",
  agy: "https://antigravity.google/docs/cli/tutorial",
  dsh: "https://github.com/DeepSeek-ai/deepseek-harness",
  pi: "https://docs.pi.dev/latest/quickstart",
  opencode: "https://www.open-code.ai/en/docs",
};

const accountLabel = {
  claude: () => t("settings.provider.anotherClaude"),
  codex: () => t("settings.provider.anotherCodex"),
  dsh: () => t("settings.provider.anotherDeepSeek"),
  pi: () => t("settings.provider.anotherPi"),
  opencode: () => t("settings.provider.anotherOpenCode"),
} as const;

const online = () => localEnvironment()?.connection === "online";
const firstInstance = (kind: AgentKind) => agents().find((agent) => agent.agentId === kind && agent.kind === kind);

function runtimeFor(id: string, kind: AgentKind, draft: Draft): RuntimeValues {
  if (!draft.another) return draft.runtime;
  const path = `~/.${kind}-s1/${id}`;
  return kind === "codex"
    ? { ...draft.runtime, shadowHomePath: draft.runtime.shadowHomePath || path }
    : { ...draft.runtime, homeDir: draft.runtime.homeDir || path };
}

function defaultDraft(kind: AgentKind, existing?: AgentView): Draft {
  const config = existing && kind !== "acp" ? agentSettings(existing.agentId) : undefined;
  return {
    accountId: existing?.agentId ?? null,
    idOverride: null,
    name: driverName(kind),
    another: false,
    runtime: config ? { ...emptyRuntime, binaryPath: config.binaryPath, homeDir: config.homeDir, shadowHomePath: config.shadowHomePath } : emptyRuntime,
    env: config?.env ?? [],
  };
}

function DriverTile(props: { kind: BuiltIn; select: (kind: BuiltIn) => void }) {
  const agent = () => firstInstance(props.kind);
  const count = () => agents().filter((entry) => entry.kind === props.kind).length;
  const missing = () => !!agent()?.checkedAt && !agent()?.health?.installed && !providerChecking(agent()!);
  const caption = () => {
    const current = agent();
    if (!current) return "";
    if (providerChecking(current)) return t("settings.provider.checkingInstall");
    if (current.health?.authStatus === "authenticated") {
      return providerPlan(current)
        ? t("settings.provider.statusWithLabel", { account: t("settings.provider.authenticated"), label: providerPlan(current) })
        : t("settings.provider.authenticated");
    }
    if (props.kind === "agy" && current.health?.installed) return providerPlan(current) || t("settings.provider.googleAccount");
    if (current.health?.installed) return current.version
      ? t("settings.provider.installedVersion", { version: providerVersion(current.version) })
      : t("settings.provider.installed");
    return current.checkedAt ? t("settings.provider.needsBinary", { binary: props.kind }) : "";
  };
  return (
    <View class="min-w-0 flex-1 rounded-(--radius-card) bg-surface-1 p-1">
      <ListItem testID={`provider-driver-${props.kind}`} label={driverName(props.kind)}
        leading={<AgentLogo kind={props.kind} size={18} />}
        description={caption() ? (
          <View class="flex-row items-center gap-1">
            <If when={agent() && providerChecking(agent()!)}><Glyph kind="spin" /></If>
            <Txt size="small" tone="3" shrink lines={1}>{caption()}</Txt>
          </View>
        ) : undefined}
        trailing={missing()
          ? <IconButton icon="external" size={24} label={t("settings.provider.installGuide")} onPress={() => void openUrl(installGuides[props.kind])} />
          : count() ? <Txt size="small" tone="4">{t("settings.provider.addedCount", { n: count() })}</Txt> : undefined}
        disabled={!online()} onPress={() => props.select(props.kind)} />
    </View>
  );
}

function DriverTiles(props: { title: string; kinds: BuiltIn[]; select: (kind: BuiltIn) => void }) {
  const pairs = () => props.kinds.reduce<BuiltIn[][]>((rows, kind, index) => {
    if (index % 2 === 0) rows.push([kind]);
    else rows[rows.length - 1]!.push(kind);
    return rows;
  }, []);
  return (
    <If when={props.kinds.length}>
      <View class="gap-2">
        <View class="px-2"><Txt size="small" tone="3">{props.title}</Txt></View>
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

function CheckRow(props: { label: string; text?: string; detail?: string | null; glyph: GlyphKind }) {
  return (
    <SettingBlock>
      <View class="flex-row items-start gap-3">
        <Glyph kind={props.glyph} />
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium">{props.label}</Txt>
          <If when={props.text}>{(text) => <Txt tone="2">{text()}</Txt>}</If>
          <If when={props.detail}>{(detail) => <Txt size="small" tone="4" lines={2}>{detail()}</Txt>}</If>
        </View>
      </View>
    </SettingBlock>
  );
}

function SetupCheck(props: { instance: Created; done: () => void }) {
  const agent = () => agents().find(({ agentId }) => agentId === props.instance.id);
  const waiting = () => !online() || !agent() || providerChecking(agent()!);
  const installed = () => !!agent()?.health?.installed;
  const signedIn = () => agent()?.health?.authStatus === "authenticated";
  const needsLogin = () => agent()?.health?.authStatus === "unauthenticated";
  const showLogin = () => installed() && !signedIn() && (needsLogin() || props.instance.kind === "agy"
    || props.instance.kind === "acp" || props.instance.kind === "dsh");
  const ready = () => !waiting() && !!agent()?.available;
  const startedLogin = signal(false);
  const installedText = () => {
    if (waiting()) return t("settings.provider.checkingInstall");
    const current = agent();
    if (!current) return "";
    if (!installed()) return providerSummary(current, true);
    const command = current.command.split("/").at(-1) || props.instance.kind;
    return t("settings.provider.foundBinary", { binary: [command, current.version && providerVersion(current.version)].filter(Boolean).join(" ") });
  };
  const account = () => {
    const current = agent();
    return current && providerSummary(current, true);
  };
  const startChat = () => {
    startNewThread(undefined, props.instance.id);
    closeSettings();
  };
  return (
    <View testID="provider-setup-check">
      <SettingCard>
        <CheckRow label={t("settings.provider.install")} text={installedText()}
          glyph={waiting() ? "spin" : installed() ? "success" : "destructive"}
          detail={!waiting() && installed() ? agent()?.health?.executable ?? agent()?.command : undefined} />
        <If when={!waiting() && installed()}>
          <CheckRow label={t("settings.provider.signInStep")} text={account() ?? ""}
            glyph={signedIn() ? "success" : needsLogin() ? "warning" : "idle"}
            detail={signedIn() && agent()?.health?.configDir && agent()?.health?.authType !== "customEndpoint"
              ? t("settings.provider.credentialSource", { path: agent()?.health?.configDir ?? "" }) : undefined} />
        </If>
        <If when={showLogin()}>
          <SettingBlock>
            <ProviderLogin id={props.instance.id} kind={props.instance.kind}
              autoStart={!waiting() && needsLogin() && !startedLogin()} onRunning={(running) => { if (running) startedLogin.set(true); }} />
          </SettingBlock>
        </If>
        <If when={ready()}>
          <CheckRow label={t("settings.provider.ready")} glyph="success" />
        </If>
      </SettingCard>
      <If when={ready() ? agent() : undefined}>
        {(current) => <ProviderDefaults agent={current()} basic />}
      </If>
      <View class="mt-5 flex-row flex-wrap items-center gap-2">
        <Txt grow size="small" tone="3">{t("settings.provider.instanceAdded", { name: props.instance.name })}</Txt>
        <If when={!waiting() && !ready()}>
          <Button variant="outline" icon="refresh" label={t("settings.agent.checkNow")} onPress={() => persist(refreshProvider(props.instance.id))} />
        </If>
        <Button label={ready() ? t("settings.provider.finish") : t("settings.provider.skipAuth")} variant="outline" onPress={props.done} testID="provider-wizard-finish" />
        <If when={ready()}>
          <Button label={t("settings.provider.startChat")} variant="solid" onPress={startChat} testID="provider-start-chat" />
        </If>
      </View>
    </View>
  );
}

function AccountOption(props: { label: string; detail: string; selected: boolean; onPress: () => void; testID: string }) {
  return (
    <View class="rounded-(--radius-card) border p-1" classList={{ "border-ink bg-surface-1": props.selected, "border-line-1": !props.selected }}>
      <ListItem testID={props.testID} label={props.label}
        trailing={props.selected ? <Icon name="check" size={14} tone="1" /> : undefined}
        description={props.detail ? <Txt size="small" tone="3" lines={1}>{props.detail}</Txt> : undefined} onPress={props.onPress} />
    </View>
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
    const same = agents().filter((entry) => entry.kind === kind());
    const chosen = drafts()[draftKey()]?.accountId;
    if (chosen) return same.find((entry) => entry.agentId === chosen);
    return same.find((entry) => entry.health?.authStatus === "authenticated")
      ?? same.find((entry) => entry.available) ?? same[0];
  });
  const draft = () => drafts()[draftKey()] ?? defaultDraft(kind(), selected());
  const updateDraft = (change: Partial<Draft>) => drafts.set({ ...drafts(), [draftKey()]: { ...draft(), ...change } });
  const saving = signal(false);
  const instance = signal<Created | null>(null);
  const attempted = signal<Created | null>(null);
  const taken = (value: string) => agents().some(({ agentId }) => agentId === value);
  const suggestedId = () => {
    const driver = kind();
    const slug = draft().name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 48);
    const base = !slug || draft().name === driverName(driver) ? driver :
      slug === driver || slug.startsWith(`${driver}_`) ? slug : `${driver}_${slug}`;
    let candidate = base;
    for (let index = 2; taken(candidate); index++) candidate = `${base}_${index}`;
    return candidate;
  };
  const id = () => draft().idOverride ?? suggestedId();
  const error = () => {
    if (!/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(id())) return t("settings.provider.idHint");
    if (taken(id())) return t("settings.provider.idTaken");
    return "";
  };
  const commandMissing = () => kind() === "acp" && !registry() && !draft().runtime.binaryPath.trim();
  const readyToSave = () => online() && !saving() && !error() && !!draft().name.trim() && !commandMissing();
  const finish = (created: Created) => {
    if (props.inline) props.begin();
    instance.set(created);
    attempted.set(null);
    stage.set("check");
  };
  effect(() => {
    const pending = attempted();
    if (!pending || !online()) return;
    const saved = agents().find((agent) => agent.agentId === pending.id && agent.kind === pending.kind && agent.name === pending.name);
    if (saved) untracked(() => finish(pending));
  });
  const save = async () => {
    if (!readyToSave()) return;
    const current = draft();
    const created = { id: id(), kind: kind(), name: current.name.trim() };
    saving.set(true);
    attempted.set(created);
    try {
      const result = await saveProvider("create", created.id, created.kind, {
        ...runtimeFor(created.id, created.kind, current), displayName: created.name, env: current.env,
      }, created.kind === "acp" ? registry() ?? undefined : undefined);
      if (result.ok) finish(created);
      else if (!instance()) {
        if (result.code !== "disconnected") attempted.set(null);
        report(result);
      }
    } finally {
      saving.set(false);
    }
  };
  const select = (driver: AgentKind, agent: RegistryAgentView | null = null) => {
    if (props.inline) props.begin();
    kind.set(driver);
    registry.set(agent);
    editingId.set(false);
    attempted.set(null);
    if (!drafts()[draftKey()]) updateDraft({ ...defaultDraft(driver, selected()), name: agent?.name ?? driverName(driver) });
    stage.set("account");
    if (driver !== "acp" && !agents().some((entry) => entry.kind === driver)) void save();
  };
  const chooseAccount = (another: boolean) => {
    if (saving() || draft().another === another) return;
    const existing = defaultDraft(kind(), selected());
    updateDraft({
      another,
      env: another ? [] : existing.env,
      runtime: {
        ...draft().runtime,
        homeDir: another
          ? kind() === "codex"
            ? existing.env.find(({ key }) => key === "CODEX_HOME")?.value || existing.runtime.homeDir
            : ""
          : existing.runtime.homeDir,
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
  const alternate = () => kind() === "acp" || kind() === "agy" || kind() === "fake" ? undefined : accountLabel[kind() as keyof typeof accountLabel];
  const title = () => instance()?.name ?? (stage() === "choose" ? t("settings.provider.add") : registry()?.name ?? driverName(kind()));
  const missing = (driver: BuiltIn) => {
    const current = firstInstance(driver);
    return !!current?.checkedAt && !current.health?.installed && !providerChecking(current);
  };
  const unknown = (driver: BuiltIn) => {
    const current = firstInstance(driver);
    return !missing(driver) && !current?.health?.installed;
  };
  return (
    <View testID="provider-wizard">
      <If when={props.inline && stage() === "choose"} else={
        <ProviderBreadcrumb title={title()} back={props.close} disabled={saving()}
          choose={stage() === "account" ? () => stage.set("choose") : undefined} />
      }>
        <View class="mb-4"><Txt size="heading" weight="medium">{title()}</Txt></View>
      </If>
      <If when={stage() === "choose"}>
        <View class="gap-5" testID="provider-choose">
          <DriverTiles title={t("settings.provider.detected")} kinds={drivers.filter((driver) => firstInstance(driver)?.health?.installed && !missing(driver))} select={select} />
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
                    detail={kind() === "codex" ? t("settings.provider.anotherCodexHint") :
                      kind() === "claude" ? t("settings.provider.claudeAccountHint") : ""}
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
            <If when={!draft().name.trim()}><Txt size="small" tone="destructive">{t("settings.provider.nameRequired")}</Txt></If>
            <View class="flex-row items-center gap-1.5">
              <Txt size="small" tone="3">{t("settings.provider.instanceId")}</Txt>
              <If when={editingId()} else={<Txt size="code" tone="3" testID="provider-instance-id">{id()}</Txt>}>
                <TextField mono width="full" autoFocus disabled={saving()} label={t("settings.provider.instanceId")}
                  placeholder={kind()} value={id()} onEdit={(idOverride) => updateDraft({ idOverride })} testID="provider-wizard-id" />
              </If>
              <IconButton icon={editingId() ? "check" : "rename"} label={t("settings.provider.editId")}
                disabled={saving()} onPress={() => editingId.update((value) => !value)} testID="provider-edit-id" />
            </View>
            <If when={error()}>{(text) => <Txt size="small" tone="destructive">{text()}</Txt>}</If>
          </View>
          <SettingCard>
          <ProviderDisclosure title={t("settings.provider.advanced")}
            reveal={kind() === "acp" && !registry()} testID="provider-advanced">
            <SettingBlock>
              <View class="gap-3">
                <RuntimeFields draft kind={kind()} config={runtimeFor(id(), kind(), draft())} id="provider-wizard" disabled={saving()}
                  onChange={(field, value) => updateDraft({ runtime: { ...draft().runtime, [field]: value } })} />
                <If when={commandMissing()}><Txt size="small" tone="3">{t("settings.provider.commandRequired")}</Txt></If>
                <Txt>{t("settings.agent.env")}</Txt>
                <EnvironmentEditor values={draft().env} disabled={saving()} save={(env) => updateDraft({ env })} />
              </View>
            </SettingBlock>
          </ProviderDisclosure>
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
