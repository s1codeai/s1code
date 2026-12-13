import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { LimitsCard } from "../src/features/usage/UsageDashboard";
import type { AgentView, LimitWindowView } from "../src/store/types";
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
  const account = () => ({
    agentId: "sample",
    kind: "claude",
    name: "Claude Code",
    limits: { windows: plans[index()], updatedAt: 90 },
  }) as AgentView;
  return (
    <View class="p-4">
      <Button testID="change-allowance" label={t("usage.refresh")} onPress={() => index.set((index() + 1) % plans.length)} />
      <LimitsCard agent={account()} now={100} compact />
    </View>
  );
}

mount(() => <Window id="main"><Fixture /></Window>);
