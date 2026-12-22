import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { refreshProvider, providerLogin } from "../../../store/settings";
import { settingsTarget as env } from "../../environments/target";
import type { AgentKind, FailureCode, TerminalView } from "../../../store/types";
import { pendingTerminalInput, terminalClose, terminalFeed, terminalResize, terminalWrite } from "../../../store/terminal";
import { Button } from "../../../ui/Button";
import { Terminal } from "../../../ui/Terminal";
import { Txt } from "../../../ui/Txt";
import { failureText } from "../../../shared/failures";
import { inBackground } from "../../../shared/feedback";

export const supportsLogin = (kind: AgentKind) => kind !== "acp" && kind !== "dsh" && kind !== "fake";

export function ProviderLogin(props: { id: string; kind: AgentKind; label?: string; autoStart?: boolean; onRunning?: (running: boolean) => void; onClose?: () => void }) {
  const active = signal<string | null>(null);
  const exit = signal<number | null>(null);
  const failure = signal<FailureCode | null>(null);
  const launch = () => {
    if (active()) return;
    exit.set(null);
    failure.set(null);
    active.set(env());
    props.onRunning?.(true);
  };
  const close = () => {
    active.set(null);
    props.onRunning?.(false);
    props.onClose?.();
  };

  watch(() => props.autoStart && supportsLogin(props.kind), (start) => {
    if (start) launch();
  });

  return (
    <View class="gap-2">
      <If when={supportsLogin(props.kind)} else={<Txt tone="3">{props.kind === "dsh" ? t("settings.provider.deepSeekAuth") : t("settings.provider.externalAuth")}</Txt>}>
        <If when={active()} else={<View class="flex-row"><Button icon="terminal" variant="outline" label={props.label ?? t("settings.provider.signIn")}
          failed={failure() ? failureText(failure()) : undefined} onPress={launch} /></View>}>
          {(envId) => (
            <>
              <If when={props.kind === "pi"}>
                <Txt size="small" tone="3">{t("settings.provider.piAuth")}</Txt>
              </If>
              <LoginTerminal envId={envId()} open={() => providerLogin(props.id, envId())}
                onError={(code) => {
                  active.set(null);
                  props.onRunning?.(false);
                  failure.set(code);
                }} onExit={(code) => {
                  exit.set(code ?? -1);
                  props.onRunning?.(false);
                  inBackground("Could not refresh the agent after sign-in", refreshProvider(props.id, envId()));
                }} />
              <If when={exit() !== null}>
                <Txt size="small" tone="3">{t("terminal.exited", { code: String(exit()) })}</Txt>
              </If>
              <View class="flex-row">
                <Button label={t("common.close")} onPress={close} testID="provider-login-close" />
              </View>
            </>
          )}
        </If>
      </If>
    </View>
  );
}

export function LoginTerminal(props: {
  envId: string;
  open: () => Promise<TerminalView>;
  onExit: (code: number | null) => void;
  onError: (code: FailureCode) => void;
}) {
  const envId = props.envId;
  const input = pendingTerminalInput(envId);
  const session = resource(() => envId, async (_, { signal }) => {
    const opened = await props.open();
    if (signal.aborted && opened.terminalId) inBackground("Could not close the sign-in terminal", terminalClose(opened.terminalId, envId));
    return opened;
  });
  watch(() => session.error() ? "internal" as const : session()?.error, (error) => {
    if (error) props.onError(error);
  });
  const id = () => session()?.terminalId || null;
  let size: { cols: number; rows: number } | undefined;
  const feed = terminalFeed(id, {
    onExit: (code) => props.onExit(code),
    closeOnDispose: true,
    onAttach(terminalId) {
      if (size) void terminalResize(terminalId, size.cols, size.rows, envId);
      const sent = input.flush(terminalId);
      if (sent) inBackground("Could not send the sign-in terminal its first input", sent);
    },
  }, envId);
  watch(feed.view, (view) => view?.focus());
  return (
    <View class="h-[200px] min-w-0 bg-background">
      <Terminal
        testID="provider-login-terminal"
        label={t("settings.provider.authentication")}
        terminalRef={feed.ref}
        onData={(data) => {
          const current = id();
          if (current) void terminalWrite(current, data, envId);
          else input.write(data);
        }}
        onResize={(cols, rows) => {
          size = { cols, rows };
          const current = id();
          if (current) void terminalResize(current, cols, rows, envId);
        }}
      />
    </View>
  );
}
