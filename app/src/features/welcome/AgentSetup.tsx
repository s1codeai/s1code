import { openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { finishingWelcome } from "./visit";
import { providerSummary } from "../settings/providers/status";
import { agentSetup, browserSignIn, FIRST_CLASS, installGuides, SetupPanel } from "../settings/providers/Setup";
import { openProviderSettings } from "../settings/providers/selection";
import { turnOnProvider } from "../../store/onboarding";
import { hasPermission, LOCAL } from "../../store/session";
import { agentSettings } from "../../store/settings";
import type { AgentKind, AgentStatus, AgentView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";

const terminalSignIn = (kind: AgentKind) => kind === "pi" || kind === "opencode";

const statusTexts: Record<AgentStatus, () => string> = {
  checking: () => t("welcome.agent.checking"),
  disabled: () => t("welcome.agent.disabled"),
  notInstalled: () => t("welcome.agent.notInstalled"),
  unauthenticated: () => t("welcome.agent.signIn"),
  ready: () => t("welcome.agent.ready"),
};

export function AgentSetupRow(props: { agent: AgentView; primary: boolean }) {
  const setup = agentSetup(() => ({ envId: LOCAL, agentId: props.agent.agentId }));
  const enable = task(() => reportAsync(turnOnProvider(LOCAL, props.agent.agentId, props.agent.kind)));
  const flow = () => errorStatus(setup.failure()) ?? setup.progress();
  const agentHint = () => {
    if (props.agent.status === "ready" && props.agent.health) return providerSummary(props.agent, false);
    return statusTexts[props.agent.status]();
  };
  const statusGlyph = () => {
    if (props.agent.status === "ready") return <Glyph kind="success" />;
    return props.agent.status === "checking" ? <Glyph kind="spin" /> : undefined;
  };
  const action = () => {
    const kind = props.agent.kind;
    const variant = props.primary ? "outline" : "ghost";
    if (finishingWelcome() || !hasPermission(LOCAL, "providersManage")) return;
    switch (props.agent.status) {
      case "disabled":
        return <Button variant={variant} label={t("welcome.agent.turnOn")} disabled={enable.busy()} busy={enable.busy()} onPress={() => void enable()} testID={`welcome-turn-on-${props.agent.agentId}`} />;
      case "notInstalled": {
        const agentId = props.agent.agentId;
        const testID = `welcome-install-${agentId}`;
        if (kind === "fake") return;
        if (kind === "acp" || agentSettings(agentId, LOCAL).binaryPath.trim()) {
          return <Button variant="outline" label={t("settings.provider.locate")} testID={testID}
            onPress={() => openProviderSettings({ envId: LOCAL, agentId, action: "locate" })} />;
        }
        return FIRST_CLASS.includes(kind)
          ? <Button variant={variant} label={t("welcome.agent.install")} onPress={() => void setup.runInstall()} testID={testID} />
          : <Button variant="outline" icon="external" label={t("settings.provider.installGuide")} testID={testID}
              onPress={() => void openUrl(installGuides[kind])} />;
      }
      case "unauthenticated":
        if (browserSignIn(kind)) return <Button variant={variant} label={t("welcome.agent.signInAction")} onPress={() => void setup.runAuth()} testID={`welcome-sign-in-${props.agent.agentId}`} />;
        return terminalSignIn(kind)
          ? <Button variant={variant} icon="terminal" label={t("welcome.agent.signInAction")} onPress={setup.runTerminal} testID={`welcome-sign-in-${props.agent.agentId}`} />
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
            status={flow()}
            leading={flow() ? undefined : statusGlyph()}
            hint={agentHint()}
            testID={`welcome-agent-status-${props.agent.agentId}`}
          />
        </View>
        <If when={setup.busy()} else={action()}>
          <Button label={t("common.cancel")} onPress={setup.cancel} testID={`welcome-cancel-${props.agent.agentId}`} />
        </If>
      </View>
      <SetupPanel envId={LOCAL} agent={props.agent} setup={setup} testID="welcome" />
    </View>
  );
}
