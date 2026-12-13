import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { UsageLimits } from "../src/features/usage/UsageDashboard";
import type { AgentView, EnvironmentView, LimitWindowView } from "../src/store/types";
import { Button } from "../src/ui/Button";

const weekly: LimitWindowView = { kind: "weekly", usedPercent: 15 };
const session: LimitWindowView = { kind: "fiveHour", usedPercent: 100 };
const plans: LimitWindowView[][] = [
  [weekly, { ...weekly, scope: "Fable", usedPercent: 2 }],
  [session, { ...weekly, usedPercent: 35 }],
  [weekly],
  [{ ...weekly, resetsAt: 50 }],
  [],
];

function Fixture() {
  const index = signal(0);
  const env = { envId: "local", connection: "online" } as EnvironmentView;
  const account = () => ({
    agentId: "sample",
    kind: "claude",
    name: "Claude Code",
    enabled: true,
    health: { installed: true },
    limits: { windows: plans[index()], updatedAt: 90 },
  }) as AgentView;
  const unreported = { agentId: "opencode", kind: "opencode", name: "OpenCode", enabled: true, health: { installed: true } } as AgentView;
  const accounts = () => [{ env, agent: account() }, { env, agent: unreported }];
  return (
    <View class="p-4">
      <Button testID="change-allowance" label={t("usage.refresh")} onPress={() => index.set((index() + 1) % plans.length)} />
      <UsageLimits agents={accounts()} machines={[env]} checking={false} now={100} compact />
      <UsageLimits agents={accounts()} machines={[env]} checking={false} now={100} />
    </View>
  );
}

mount(() => <Window id="main"><Fixture /></Window>);
