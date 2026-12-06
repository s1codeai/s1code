import { cleanup, effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { refreshProvider, providerLogin } from "../../../store/settings";
import type { AgentKind } from "../../../store/types";
import { terminalAttach, terminalClose, terminalResize, terminalWrite } from "../../../store/terminal";
import { Button } from "../../../ui/Button";
import { Terminal, type TerminalRef } from "../../../ui/Terminal";
import { Txt } from "../../../ui/Txt";
import { report } from "../../../shared/feedback";

export const supportsLogin = (kind: AgentKind) => kind !== "acp" && kind !== "dsh" && kind !== "fake";

export function ProviderLogin(props: { id: string; kind: AgentKind; label?: string; autoStart?: boolean; onRunning?: (running: boolean) => void; onClose?: () => void }) {
  const active = signal("");
  const launching = signal(false);
  const exit = signal<number | null>(null);
  const unmounted = new AbortController();
  const mounted = () => !unmounted.signal.aborted;
  cleanup(() => unmounted.abort());

  const launch = async () => {
    launching.set(true);
    props.onRunning?.(true);
    try {
      const terminal = await providerLogin(props.id);
      if (terminal.error) {
        if (mounted()) {
          props.onRunning?.(false);
          report({ ok: false, code: terminal.error });
        }
      } else if (!mounted()) {
        void terminalClose(terminal.terminalId);
      } else {
        exit.set(null);
        active.set(terminal.terminalId);
      }
    } finally {
      if (mounted()) launching.set(false);
    }
  };

  watch(() => props.autoStart && supportsLogin(props.kind), (start) => {
    if (start) void launch();
  });

  return (
    <View class="gap-2">
      <If when={supportsLogin(props.kind)} else={<Txt tone="3">{props.kind === "dsh" ? t("settings.provider.deepSeekAuth") : t("settings.provider.externalAuth")}</Txt>}>
        <If when={active()} else={<View class="flex-row"><Button icon="terminal" variant="outline" busy={launching()} label={props.label ?? t("settings.provider.signIn")} onPress={() => void launch()} /></View>}>
          {(id) => (
            <>
              <If when={props.kind === "pi"}>
                <Txt size="small" tone="3">{t("settings.provider.piAuth")}</Txt>
              </If>
              <LoginTerminal id={id()} onExit={(code) => {
                exit.set(code ?? -1);
                props.onRunning?.(false);
                void refreshProvider(props.id);
              }} />
              <If when={exit() !== null}>
                <Txt size="small" tone="3">{t("terminal.exited", { code: String(exit()) })}</Txt>
              </If>
              <View class="flex-row">
                <Button label={t("common.close")} onPress={() => { active.set(""); props.onRunning?.(false); props.onClose?.(); }} />
              </View>
            </>
          )}
        </If>
      </If>
    </View>
  );
}

function LoginTerminal(props: { id: string; onExit: (code: number | null) => void }) {
  let view: TerminalRef | undefined;
  let queue: string[] = [];
  effect(() => {
    const id = props.id;
    const stop = terminalAttach(id, (data, reset) => {
      if (reset) {
        queue = [];
        view?.reset();
      }
      if (view) view.write(data);
      else queue.push(data);
    }, props.onExit);
    return () => {
      stop();
      void terminalClose(id);
    };
  });
  return (
    <View class="h-[200px] min-w-0 bg-background">
      <Terminal
        testID="provider-login-terminal"
        label={t("settings.provider.authentication")}
        terminalRef={(ref) => {
          view = ref;
          for (const data of queue) ref.write(data);
          queue = [];
          ref.focus();
        }}
        onData={(data) => { void terminalWrite(props.id, data); }}
        onResize={(cols, rows) => { void terminalResize(props.id, cols, rows); }}
      />
    </View>
  );
}
