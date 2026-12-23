import { cleanup, openUrl, platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../../shared/failures";
import { reportAsync } from "../../../shared/feedback";
import { CopyButton } from "../../../shared/CopyButton";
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
} from "../../../store/onboarding";
import { LOCAL } from "../../../store/session";
import type { AgentKind, AgentView, AuthPhase, AuthView, FailureCode, InstallPhase, InstallView, SetupFailure } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { valueFrame } from "../../../ui/styles";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { LoginTerminal } from "./Login";
import type { BuiltIn } from "./runtime";

export const installGuides: Record<BuiltIn, string> = {
  claude: "https://code.claude.com/docs/en/overview",
  codex: "https://learn.chatgpt.com/docs/cli",
  agy: "https://antigravity.google/docs/cli/tutorial",
  grok: "https://docs.grok.com/build/overview",
  dsh: "https://github.com/DeepSeek-ai/deepseek-harness",
  pi: "https://docs.pi.dev/latest/quickstart",
  opencode: "https://www.open-code.ai/en/docs",
};

export const FIRST_CLASS: AgentKind[] = ["claude", "codex", "agy", "grok"];

export const browserSignIn = (kind: AgentKind) => FIRST_CLASS.includes(kind);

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

function AuthPanel(props: { envId: string; agent: AgentView; view: AuthView; testID: string }) {
  const answer = signal("");
  const interaction = () => props.view.interaction ?? undefined;
  const submit = () => {
    const current = interaction();
    const flow = props.view.flowId;
    if (!current || !flow || !answer().trim()) return;
    const value = answer().trim();
    answer.set("");
    void reportSetup(current.field
      ? respondProviderAuth(props.envId, props.agent.agentId, flow, current.id, current.field, value)
      : completeProviderAuth(props.envId, props.agent.agentId, flow, value));
  };
  return (
    <View class="gap-2" testID={`${props.testID}-auth-${props.agent.agentId}`}>
      <Txt size="small" tone="3">{props.view.phase ? authPhases[props.view.phase]() : t("welcome.auth.starting")}</Txt>
      <If when={interaction()?.url ?? props.view.authorizationUrl}>
        {(url) => (
          <View class="flex-row items-center gap-2">
            <Txt size="code" tone="3" lines={1} shrink grow>{new URL(url()).host}</Txt>
            <Button variant="outline" icon="external" label={t("welcome.auth.open")} onPress={() => void openUrl(url())} testID={`${props.testID}-auth-open-${props.agent.agentId}`} />
          </View>
        )}
      </If>
      <If when={interaction()?.userCode}>
        {(code) => (
          <View class={valueFrame}>
            <Txt size="title" weight="medium" grow testID={`${props.testID}-auth-code-${props.agent.agentId}`}>{code()}</Txt>
            <CopyButton label={t("connect.copyCode")} text={code} />
          </View>
        )}
      </If>
      <If when={interaction()?.acceptsCallback || interaction()?.field ? interaction() : undefined}>
        {(current) => (
          <View class="flex-row items-center gap-2">
            <TextField
              testID={`${props.testID}-auth-input-${props.agent.agentId}`}
              label={current().field ?? t("welcome.auth.paste")}
              placeholder={current().field ?? t("welcome.auth.paste")}
              value={answer()}
              width="full"
              onEdit={answer.set}
            />
            <Button variant="solid" label={t("welcome.auth.submit")} disabled={!answer().trim()} onPress={submit} testID={`${props.testID}-auth-submit-${props.agent.agentId}`} />
          </View>
        )}
      </If>
    </View>
  );
}

export function agentSetup(target: () => { envId: string; agentId: string }) {
  const install = signal<InstallView | null>(null);
  const auth = signal<AuthView | null>(null);
  const terminal = signal(false);
  const failure = signal<string | null>(null);
  const unmounted = new AbortController();
  const live = () => !unmounted.signal.aborted;
  cleanup(() => unmounted.abort());
  const runInstall = async () => {
    const { envId, agentId } = target();
    failure.set(null);
    let view = await startProviderInstall(envId, agentId);
    while (live()) {
      install.set(view);
      if (view.error) {
        install.set(null);
        failure.set(failureText(view.error));
        return;
      }
      if (finishedInstall(view.phase)) break;
      view = await providerInstallState(envId, agentId, view.revision);
    }
    if (view.failure) failure.set(setupFailures[view.failure]());
    install.set(null);
    if (view.phase === "succeeded") await refreshProviders(envId);
  };
  const runAuth = async () => {
    const { envId, agentId } = target();
    failure.set(null);
    let view = await startProviderAuth(envId, agentId, platform.os === "web" || envId !== LOCAL ? "client" : "server");
    while (live()) {
      auth.set(view);
      if (view.error) {
        auth.set(null);
        failure.set(failureText(view.error));
        return;
      }
      if (finishedAuth(view.phase)) break;
      view = await providerAuthState(envId, agentId, view.revision);
    }
    if (view.failure) failure.set(setupFailures[view.failure]());
    auth.set(null);
    if (view.phase === "succeeded") await refreshProviders(envId);
  };
  const runTerminal = () => {
    failure.set(null);
    terminal.set(true);
  };
  const cancel = () => {
    const { envId, agentId } = target();
    const installing = install();
    const signing = auth();
    if (installing?.operationId) void reportSetup(cancelProviderInstall(envId, agentId, installing.operationId));
    if (signing?.flowId) void reportSetup(cancelProviderAuth(envId, agentId, signing.flowId));
    install.set(null);
    auth.set(null);
    terminal.set(false);
  };
  return {
    failure,
    auth,
    terminal,
    runInstall,
    runAuth,
    runTerminal,
    cancel,
    busy: () => install() !== null || auth() !== null || terminal(),
    progress: () => {
      const phase = install()?.phase;
      return phase ? installPhases[phase]() : undefined;
    },
  };
}

export type AgentSetup = ReturnType<typeof agentSetup>;

export function SetupPanel(props: { envId: string; agent: AgentView; setup: AgentSetup; testID: string }) {
  return (
    <>
      <If when={props.setup.auth()}>{(view) => <AuthPanel envId={props.envId} agent={props.agent} view={view()} testID={props.testID} />}</If>
      <If when={props.setup.terminal()}>
        <If when={props.agent.kind === "pi"}><Txt size="small" tone="3">{t("settings.provider.piAuth")}</Txt></If>
        <LoginTerminal envId={props.envId} open={() => providerSetupTerminal(props.envId, props.agent.agentId, "terminalSignIn")}
          onError={(code) => {
            props.setup.failure.set(failureText(code));
            props.setup.terminal.set(false);
          }} onExit={(code) => {
            props.setup.terminal.set(false);
            if (code) props.setup.failure.set(setupFailures.signInFailed());
            void refreshProviders(props.envId);
          }} />
      </If>
    </>
  );
}
