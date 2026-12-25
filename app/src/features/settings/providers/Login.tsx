import { resource, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import type { AgentKind, FailureCode, TerminalView } from "../../../store/types";
import { pendingTerminalInput, terminalClose, terminalFeed, terminalResize, terminalWrite } from "../../../store/terminal";
import { corner } from "../../../ui/control";
import { Terminal } from "../../../ui/Terminal";
import { inBackground } from "../../../shared/feedback";

export const supportsLogin = (kind: AgentKind) => kind !== "acp" && kind !== "dsh" && kind !== "fake";

export function LoginTerminal(props: {
  envId: string;
  height?: number;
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
    <View class={`min-w-0 overflow-hidden border border-line-2 bg-background p-1 ${corner.card}`} style={{ height: props.height ?? 280 }}>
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
