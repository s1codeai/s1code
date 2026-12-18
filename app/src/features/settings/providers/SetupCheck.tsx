import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { refreshProvider } from "../../../store/settings";
import { agentOf, hasPermission } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import { newThreadEnv, preferredProject, startNewThread } from "../../../store/selection";
import type { AgentKind } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { SettingBlock, SettingCard } from "../../../ui/Setting";
import { LineMark, Txt } from "../../../ui/Txt";
import { persist } from "../../../shared/feedback";
import { baseName } from "../../thread/paths";
import { closeSettings } from "../navigation";
import { ProviderDefaults } from "./Models";
import { ProviderLogin } from "./Login";
import { providerChecking, providerSummary, providerVersion } from "./status";

export type Created = { id: string; kind: AgentKind; name: string };

function CheckRow(props: { label: string; text?: string; detail?: string | null; glyph: GlyphKind }) {
  return (
    <SettingBlock>
      <View class="flex-row items-start gap-3">
        <LineMark><Glyph kind={props.glyph} /></LineMark>
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium">{props.label}</Txt>
          <If when={props.text}>{(text) => <Txt tone="2">{text()}</Txt>}</If>
          <If when={props.detail}>{(detail) => <Txt size="small" tone="4" lines={2}>{detail()}</Txt>}</If>
        </View>
      </View>
    </SettingBlock>
  );
}

export function SetupCheck(props: { instance: Created; done: () => void }) {
  const agent = () => agentOf(props.instance.id, env());
  const waiting = () => {
    const current = agent();
    return !hasPermission(env(), "providersManage") || !current || providerChecking(current);
  };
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
    const command = baseName(current.command) || props.instance.kind;
    return t("settings.provider.foundBinary", { binary: [command, current.version && providerVersion(current.version)].filter(Boolean).join(" ") });
  };
  const installGlyph = (): GlyphKind => {
    if (waiting()) return "spin";
    return installed() ? "success" : "destructive";
  };
  const signInGlyph = (): GlyphKind => {
    if (signedIn()) return "success";
    return needsLogin() ? "warning" : "idle";
  };
  const account = () => {
    const current = agent();
    return current && providerSummary(current, true);
  };
  const startChat = () => {
    startNewThread({ envId: env(), projectId: env() === newThreadEnv() ? preferredProject() : null }, { providerId: props.instance.id });
    closeSettings();
  };
  return (
    <View testID="provider-setup-check">
      <SettingCard>
        <CheckRow label={t("settings.provider.install")} text={installedText()}
          glyph={installGlyph()}
          detail={!waiting() && installed() ? agent()?.health?.executable ?? agent()?.command : undefined} />
        <If when={!waiting() && installed()}>
          <CheckRow label={t("settings.provider.signInStep")} text={account() ?? ""}
            glyph={signInGlyph()}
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
        {(current) => <ProviderDefaults agent={current()} />}
      </If>
      <View class="mt-5 flex-row flex-wrap items-center gap-2">
        <Txt grow size="small" tone="3">{t("settings.provider.instanceAdded", { name: props.instance.name })}</Txt>
        <If when={!waiting() && !ready()}>
          <Button variant="outline" icon="refresh" label={t("settings.agent.checkNow")} onPress={() => persist(refreshProvider(props.instance.id, env()))} />
        </If>
        <Button label={ready() ? t("settings.provider.finish") : t("settings.provider.skipAuth")} variant="outline" onPress={props.done} testID="provider-wizard-finish" />
        <If when={ready()}>
          <Button label={t("settings.provider.startChat")} variant="solid" onPress={startChat} testID="provider-start-chat" />
        </If>
      </View>
    </View>
  );
}
