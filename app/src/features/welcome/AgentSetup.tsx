import { cleanup, openUrl, platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { providerSummary } from "../settings/providers/status";
import { installGuides } from "../settings/providers/DriverTiles";
import { openProviderSettings } from "../settings/providers/selection";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";
import {
  cancelProviderAuth,
  cancelProviderInstall,
  completeProviderAuth,
  providerAuthState,
  providerInstallState,
  providerSetupTerminal,
  refreshProviders,
  respondProviderAuth,
  startProviderAuth,
  startProviderInstall,
  turnOnProvider,
} from "../../store/onboarding";
import { LOCAL } from "../../store/session";
import { agentSettings } from "../../store/settings";
import type { AgentKind, AgentStatus, AgentView, AuthPhase, AuthView, FailureCode, InstallPhase, InstallView, SetupFailure } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { LoginTerminal } from "../settings/providers/Login";
import { CopyButton } from "../../shared/CopyButton";

export const FIRST_CLASS: AgentKind[] = ["claude", "codex", "agy"];

const builtInSignIn = (kind: AgentKind) => FIRST_CLASS.includes(kind);
const terminalSignIn = (kind: AgentKind) => kind === "pi" || kind === "opencode";

const statusTexts: Record<AgentStatus, () => string> = {
  checking: () => t("welcome.agent.checking"),
  disabled: () => t("welcome.agent.disabled"),
  notInstalled: () => t("welcome.agent.notInstalled"),
  unauthenticated: () => t("welcome.agent.signIn"),
  ready: () => t("welcome.agent.ready"),
};

const installPhases: Record<InstallPhase, () => string> = {
  idle: () => t("welcome.install.starting"),
  downloading: () => t("welcome.install.downloading"),
  extracting: () => t("welcome.install.extracting"),
  verifying: () => t("welcome.install.verifying"),
  succeeded: () => t("welcome.install.done"),
  failed: () => t("welcome.install.failed"),
  cancelled: () => t("welcome.install.cancelled"),
};

const authPhases: Record<AuthPhase, () => string> = {
  idle: () => t("welcome.auth.starting"),
  starting: () => t("welcome.auth.starting"),
  waiting: () => t("welcome.auth.waiting"),
  verifying: () => t("welcome.auth.verifying"),
  succeeded: () => t("welcome.auth.done"),
  failed: () => t("welcome.auth.failed"),
  cancelled: () => t("welcome.install.cancelled"),
};

const setupFailures: Record<SetupFailure, () => string> = {
  installFailed: () => t("welcome.failure.install"),
  signInFailed: () => t("welcome.failure.signIn"),
  verificationFailed: () => t("welcome.failure.verification"),
  deviceCodeDisabled: () => t("welcome.failure.deviceCode"),
  timedOut: () => t("welcome.failure.timedOut"),
};

const finishedInstall = (phase: InstallPhase | null | undefined) => phase === "succeeded" || phase === "failed" || phase === "cancelled";
function reportSetup(pending: Promise<{ error?: FailureCode | null }>): Promise<void> {
  return reportAsync(pending.then((view) => (view.error ? { ok: false, code: view.error } : { ok: true })));
}

const finishedAuth = (phase: AuthPhase | null | undefined) => phase === "succeeded" || phase === "failed" || phase === "cancelled";

function AuthPanel(props: { agent: AgentView; view: AuthView }) {
  const answer = signal("");
  const interaction = () => props.view.interaction ?? undefined;
  const submit = () => {
    const current = interaction();
    const flow = props.view.flowId;
    if (!current || !flow || !answer().trim()) return;
    const value = answer().trim();
    answer.set("");
    void reportSetup(current.field
      ? respondProviderAuth(LOCAL, props.agent.agentId, flow, current.id, current.field, value)
      : completeProviderAuth(LOCAL, props.agent.agentId, flow, value));
  };
  return (
    <View class="gap-2" testID={`welcome-auth-${props.agent.agentId}`}>
      <Txt size="small" tone="3">{props.view.phase ? authPhases[props.view.phase]() : t("welcome.auth.starting")}</Txt>
      <If when={interaction()?.url ?? props.view.authorizationUrl}>
        {(url) => (
          <View class="flex-row items-center gap-2">
            <Txt size="code" tone="3" lines={1} shrink grow>{new URL(url()).host}</Txt>
            <Button variant="outline" icon="external" label={t("welcome.auth.open")} onPress={() => void openUrl(url())} testID={`welcome-auth-open-${props.agent.agentId}`} />
          </View>
        )}
      </If>
      <If when={interaction()?.userCode}>
        {(code) => (
          <View class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-2 px-2.5 py-1.5">
            <Txt size="title" weight="medium" grow testID={`welcome-auth-code-${props.agent.agentId}`}>{code()}</Txt>
            <CopyButton label={t("connect.copyCode")} text={code} />
          </View>
        )}
      </If>
      <If when={interaction()?.acceptsCallback || interaction()?.field ? interaction() : undefined}>
        {(current) => (
          <View class="flex-row items-center gap-2">
            <TextField
              testID={`welcome-auth-input-${props.agent.agentId}`}
              label={current().field ?? t("welcome.auth.paste")}
              placeholder={current().field ?? t("welcome.auth.paste")}
              value={answer()}
              width="full"
              onEdit={answer.set}
            />
            <Button variant="solid" label={t("welcome.auth.submit")} disabled={!answer().trim()} onPress={submit} testID={`welcome-auth-submit-${props.agent.agentId}`} />
          </View>
        )}
      </If>
    </View>
  );
}

export function AgentSetupRow(props: { agent: AgentView; primary: boolean }) {
  const install = signal<InstallView | null>(null);
  const auth = signal<AuthView | null>(null);
  const terminal = signal(false);
  const failure = signal<string | null>(null);
  const agentHint = () => {
    const phase = install()?.phase;
    if (phase) return installPhases[phase]();
    if (props.agent.status === "ready" && props.agent.health) return providerSummary(props.agent, false);
    return statusTexts[props.agent.status]();
  };
  const statusGlyph = () => {
    if (props.agent.status === "ready") return <Glyph kind="success" />;
    return props.agent.status === "checking" ? <Glyph kind="spin" /> : undefined;
  };
  const unmounted = new AbortController();
  const live = () => !unmounted.signal.aborted;
  cleanup(() => unmounted.abort());
  const runInstall = async () => {
    failure.set(null);
    let view = await startProviderInstall(LOCAL, props.agent.agentId);
    while (live()) {
      install.set(view);
      if (view.error) {
        failure.set(failureText(view.error));
        return;
      }
      if (finishedInstall(view.phase)) break;
      view = await providerInstallState(LOCAL, props.agent.agentId, view.revision);
    }
    if (view.failure) failure.set(setupFailures[view.failure]());
    if (view.phase === "succeeded") {
      install.set(null);
      await refreshProviders(LOCAL);
    }
  };
  const runAuth = async () => {
    failure.set(null);
    let view = await startProviderAuth(LOCAL, props.agent.agentId, platform.os === "web" ? "client" : "server");
    while (live()) {
      auth.set(view);
      if (view.error) {
        failure.set(failureText(view.error));
        return;
      }
      if (finishedAuth(view.phase)) break;
      view = await providerAuthState(LOCAL, props.agent.agentId, view.revision);
    }
    if (view.failure) failure.set(setupFailures[view.failure]());
    if (view.phase === "succeeded") {
      auth.set(null);
      await refreshProviders(LOCAL);
    }
  };
  const runTerminal = () => {
    failure.set(null);
    terminal.set(true);
  };
  const cancel = () => {
    const installing = install();
    const signing = auth();
    if (installing?.operationId) void reportSetup(cancelProviderInstall(LOCAL, props.agent.agentId, installing.operationId));
    if (signing?.flowId) void reportSetup(cancelProviderAuth(LOCAL, props.agent.agentId, signing.flowId));
    install.set(null);
    auth.set(null);
    terminal.set(false);
  };
  const busy = () => install() !== null || auth() !== null || terminal();
  const action = () => {
    const kind = props.agent.kind;
    const variant = props.primary ? "solid" : "outline";
    switch (props.agent.status) {
      case "disabled":
        return <Button variant={variant} label={t("welcome.agent.turnOn")} onPress={() => void turnOnProvider(LOCAL, props.agent.agentId, kind)} testID={`welcome-turn-on-${props.agent.agentId}`} />;
      case "notInstalled": {
        const agentId = props.agent.agentId;
        const testID = `welcome-install-${agentId}`;
        if (kind === "fake") return;
        if (kind === "acp" || agentSettings(agentId, LOCAL).binaryPath.trim()) {
          return <Button variant="outline" label={t("settings.provider.locate")} testID={testID}
            onPress={() => openProviderSettings({ envId: LOCAL, agentId, action: "locate" })} />;
        }
        return FIRST_CLASS.includes(kind)
          ? <Button variant={variant} label={t("welcome.agent.install")} onPress={() => void runInstall()} testID={testID} />
          : <Button variant="outline" icon="external" label={t("settings.provider.installGuide")} testID={testID}
              onPress={() => void openUrl(installGuides[kind])} />;
      }
      case "unauthenticated":
        if (builtInSignIn(kind)) return <Button variant={variant} label={t("welcome.agent.signInAction")} onPress={() => void runAuth()} testID={`welcome-sign-in-${props.agent.agentId}`} />;
        return terminalSignIn(kind)
          ? <Button variant={variant} icon="terminal" label={t("welcome.agent.signInAction")} onPress={runTerminal} testID={`welcome-sign-in-${props.agent.agentId}`} />
          : undefined;
      case "checking":
      case "ready":
        return undefined;
    }
  };
  return (
    <View testID={`welcome-agent-${props.agent.agentId}`} class="gap-2 py-2">
      <View class="flex-row items-center gap-3">
        <AgentLogo kind={props.agent.kind} size={18} />
        <View class="min-w-0 flex-1">
          <Txt lines={1}>{props.agent.name}</Txt>
          <StatusLine
            status={errorStatus(failure())}
            leading={failure() ? undefined : statusGlyph()}
            hint={agentHint()}
            testID={`welcome-agent-status-${props.agent.agentId}`}
          />
        </View>
        <If when={busy()} else={action()}>
          <Button label={t("common.cancel")} onPress={cancel} testID={`welcome-cancel-${props.agent.agentId}`} />
        </If>
      </View>
      <If when={auth()}>{(view) => <AuthPanel agent={props.agent} view={view()} />}</If>
      <If when={terminal()}>
        <LoginTerminal envId={LOCAL} open={() => providerSetupTerminal(LOCAL, props.agent.agentId, "terminalSignIn")}
          onError={(code) => {
            failure.set(failureText(code));
            terminal.set(false);
          }} onExit={() => {
            terminal.set(false);
            void refreshProviders(LOCAL);
          }} />
      </If>
    </View>
  );
}
