import { batch, cleanup, computed, openUrl, platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../../lib/reactive";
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
  respondProviderAuth,
  startProviderAuth,
  startProviderInstall,
} from "../../../store/onboarding";
import { agentOf, isOnline, LOCAL } from "../../../store/session";
import { refreshProvider } from "../../../store/settings";
import type {
  AgentKind, AgentView, AuthInteractionView, AuthPhase, AuthView, FailureCode, InstallPhase, InstallView, SetupFailure, TerminalStep,
} from "../../../store/types";
import { Button } from "../../../ui/Button";
import { busyStatus } from "../../../ui/Status";
import { valueFrame } from "../../../ui/styles";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { LoginTerminal, supportsLogin } from "./Login";
import { drivers, type BuiltIn } from "./runtime";

export const installGuides: Record<BuiltIn, string> = {
  claude: "https://code.claude.com/docs/en/overview",
  codex: "https://learn.chatgpt.com/docs/cli",
  agy: "https://antigravity.google/docs/cli/tutorial",
  grok: "https://docs.grok.com/build/overview",
  dsh: "https://github.com/DeepSeek-ai/deepseek-harness",
  pi: "https://docs.pi.dev/latest/quickstart",
  opencode: "https://www.open-code.ai/en/docs",
};

const openGuide = (kind: AgentKind) => {
  const driver = drivers.find((each) => each === kind);
  if (driver) void openUrl(installGuides[driver]);
};

export function InstallButton(props: { agent: AgentView; variant: "outline" | "ghost"; disabled?: boolean; busy?: boolean; testID: string; onPress: () => void }) {
  return (
    <If when={supportsLogin(props.agent.kind)} else={
      <Button variant={props.variant} icon="external" label={t("settings.provider.installGuide")} testID={props.testID} onPress={() => openGuide(props.agent.kind)} />
    }>
      <Button variant={props.variant} label={t("settings.provider.install")} disabled={props.disabled} busy={props.busy} testID={props.testID} onPress={props.onPress} />
    </If>
  );
}

export const FIRST_CLASS: AgentKind[] = ["claude", "codex", "agy", "grok"];

export const browserSignIn = (kind: AgentKind) => FIRST_CLASS.includes(kind);
export const terminalSignIn = (kind: AgentKind) => kind === "pi" || kind === "opencode";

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

function AuthPanel(props: { envId: string; agent: AgentView; view: AuthView; status: boolean; testID: string }) {
  const answer = signal("");
  const interaction = () => props.view.interaction ?? undefined;
  const asks = (current: AuthInteractionView) => current.field ? t("welcome.auth.apiKey") : t("welcome.auth.paste");
  const submit = task(async () => {
    const current = interaction();
    const flow = props.view.flowId;
    const value = answer().trim();
    if (!current || !flow || !value) return;
    const sent = current.field
      ? respondProviderAuth(props.envId, props.agent.agentId, flow, current.id, current.field, value)
      : completeProviderAuth(props.envId, props.agent.agentId, flow, value);
    await reportSetup(sent);
    if (!(await sent).error && answer().trim() === value) answer.set("");
  });
  return (
    <View class="gap-2" testID={`${props.testID}-auth-${props.agent.agentId}`}>
      <If when={props.status}>
        <Txt size="small" tone="3">{props.view.phase ? authPhases[props.view.phase]() : t("welcome.auth.starting")}</Txt>
      </If>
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
              label={asks(current())}
              placeholder={asks(current())}
              value={answer()}
              width="full"
              masked={current().secret || undefined}
              autoFocus
              submitOnly
              onEdit={answer.set}
              onCommit={() => void submit()}
            />
            <Button variant="solid" label={t("welcome.auth.submit")} disabled={!answer().trim()} busy={submit.busy()} onPress={() => void submit()} testID={`${props.testID}-auth-submit-${props.agent.agentId}`} />
          </View>
        )}
      </If>
    </View>
  );
}

const runningInstall = (view: InstallView) => !!view.operationId && view.phase !== "idle" && !finishedInstall(view.phase);
const runningAuth = (view: AuthView) => !!view.flowId && view.phase !== "idle" && !finishedAuth(view.phase);

export type SetupStep = "install" | "signIn" | "key";

export function agentSetup(target: () => { envId: string; agentId: string }) {
  const starting = signal<SetupStep | null>(null);
  const install = signal<InstallView | null>(null);
  const auth = signal<AuthView | null>(null);
  const terminal = signal<TerminalStep | null>(null);
  const failure = signal<string | null>(null);
  const succeeded = signal<"install" | "auth" | null>(null);
  const unmounted = new AbortController();
  const run = latest();
  cleanup(() => unmounted.abort());
  const agent = () => agentOf(target().agentId, target().envId);
  const health = () => agent()?.health;
  const busy = () => install() !== null || auth() !== null || terminal() !== null;
  const settle = (message: string | null = null) => batch(() => {
    failure.set(message);
    succeeded.set(null);
    starting.set(null);
    install.set(null);
    auth.set(null);
  });
  const begin = (step: SetupStep | null) => {
    const current = run();
    settle();
    starting.set(step);
    return () => current() && !unmounted.signal.aborted;
  };
  const followInstall = async (first: Promise<InstallView>, live: () => boolean) => {
    const { envId, agentId } = target();
    const kind = agent()?.kind;
    let view = await first;
    while (live()) {
      if (view.error === "invalidParams" && kind) {
        openGuide(kind);
        return settle();
      }
      if (view.error) return settle(failureText(view.error));
      if (view.phase === "succeeded") return succeeded.set("install");
      if (view.failure === "installFailed" && kind === "pi") {
        settle();
        return terminal.set("terminalInstall");
      }
      if (finishedInstall(view.phase)) return settle(view.failure ? setupFailures[view.failure]() : null);
      batch(() => {
        starting.set(null);
        install.set(view);
      });
      view = await providerInstallState(envId, agentId, view.revision);
    }
  };
  const followAuth = async (first: Promise<AuthView>, live: () => boolean) => {
    const { envId, agentId } = target();
    let view = await first;
    while (live()) {
      if (view.error) return settle(failureText(view.error));
      if (view.phase === "succeeded") return succeeded.set("auth");
      if (finishedAuth(view.phase)) return settle(view.failure ? setupFailures[view.failure]() : null);
      batch(() => {
        starting.set(null);
        auth.set(view);
      });
      view = await providerAuthState(envId, agentId, view.revision);
    }
  };
  const runInstall = () => {
    const { envId, agentId } = target();
    return followInstall(startProviderInstall(envId, agentId), begin("install"));
  };
  const runAuth = (method?: string) => {
    const { envId, agentId } = target();
    const mode = platform.os === "web" || envId !== LOCAL ? "client" : "server";
    return followAuth(startProviderAuth(envId, agentId, mode, method), begin(method ? "key" : "signIn"));
  };
  const resume = async () => {
    const { envId, agentId } = target();
    const [installing, signing] = await Promise.all([providerInstallState(envId, agentId), providerAuthState(envId, agentId)]);
    if (busy() || unmounted.signal.aborted) return;
    if (runningInstall(installing)) void followInstall(Promise.resolve(installing), begin(null));
    else if (runningAuth(signing)) void followAuth(Promise.resolve(signing), begin(null));
  };
  watch(computed(() => isOnline(target().envId)), (online) => {
    if (online) void resume();
  });
  watch(computed(() => [health()?.installed, health()?.authStatus, health()?.email].join("/")), () => failure.set(null));
  const caughtUp: Record<"install" | "auth", () => boolean> = {
    install: () => !!health()?.installed,
    auth: () => health()?.authStatus !== "unauthenticated",
  };
  watch(computed(() => {
    const flow = succeeded();
    return flow !== null && caughtUp[flow]();
  }), (ready) => {
    if (ready) settle();
  });
  const runTerminal = () => {
    failure.set(null);
    terminal.set("terminalSignIn");
  };
  const cancel = () => {
    const { envId, agentId } = target();
    const installing = install();
    const signing = auth();
    if (installing?.operationId) void reportSetup(cancelProviderInstall(envId, agentId, installing.operationId));
    if (signing?.flowId) void reportSetup(cancelProviderAuth(envId, agentId, signing.flowId));
    if (terminal()) void refreshProvider(agentId, envId);
    run();
    settle();
    terminal.set(null);
  };
  return {
    failure,
    starting: () => starting(),
    install,
    auth,
    terminal,
    runInstall,
    runAuth,
    runTerminal,
    cancel,
    cancelLabel: () => terminal() ? t("common.close") : t("common.cancel"),
    busy,
    progress: () => {
      const phase = install()?.phase;
      return phase ? busyStatus(installPhases[phase]()) : null;
    },
  };
}

export type AgentSetup = ReturnType<typeof agentSetup>;

const terminalHints: Record<TerminalStep, () => string> = {
  terminalInstall: () => t("settings.provider.terminalInstall"),
  terminalSignIn: () => t("settings.provider.terminalSignIn"),
};

export function SetupPanel(props: { envId: string; agent: AgentView; setup: AgentSetup; status?: boolean; terminalHeight?: number; testID: string }) {
  return (
    <>
      <If when={props.setup.auth()}>
        {(view) => <AuthPanel envId={props.envId} agent={props.agent} view={view()} status={props.status ?? true} testID={props.testID} />}
      </If>
      <Each of={[props.setup.terminal()].filter((step) => step !== null)} key={(step) => step}>
        {(step) => (
          <>
            <If when={props.status ?? true}><Txt size="small" tone="3">{terminalHints[step()]()}</Txt></If>
            <LoginTerminal envId={props.envId} height={props.terminalHeight} open={() => providerSetupTerminal(props.envId, props.agent.agentId, step())}
              onError={(code) => {
                props.setup.failure.set(failureText(code));
                props.setup.terminal.set(null);
              }} onExit={(code) => {
                const failed = step() === "terminalInstall" ? setupFailures.installFailed : setupFailures.signInFailed;
                props.setup.terminal.set(null);
                if (code) props.setup.failure.set(failed());
                void refreshProvider(props.agent.agentId, props.envId);
              }} />
          </>
        )}
      </Each>
    </>
  );
}
