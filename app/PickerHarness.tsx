import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { ModelPicker } from "./src/features/composer/ModelPicker";
import { messageParts } from "./src/features/thread/Bubble";
import { restoreLocale } from "./src/i18n/locale";
import { modelOf, pickerSelection } from "./src/store/models";
import { agents, LOCAL } from "./src/store/session";
import { boot } from "./src/store/selection";
import type { AgentView, ModelSelectionView, PermissionMode } from "./src/store/types";
import { restoreTheme } from "./src/ui/appearance";
import { MessageText } from "./src/ui/MessageText";

const sample =
  "Hand the parser fix to model:fake/profile then compare with model:fake/tools-rich and see [fix parser](s1-context://v1/thread/thr_01M8NRCKEAZ7TJ9G0XFS87NAN3). Unknown: model:fake/unknown-example";

const agent = signal("fake");
const model = signal("profile");
const effort = signal("");
const tier = signal("");
const permission = signal<PermissionMode>("approvalRequired");

function catalog(): AgentView[] {
  const live = agents();
  const fake = live.find((entry) => entry.kind === "fake");
  if (!fake) return live;
  const models = ["low", "high"].map((level) => ({
    modelId: `gemini-4-neon-${level}`,
    name: `Gemini 4 Neon (${level === "low" ? "Low" : "High"})`,
    efforts: [], effortNames: [], serviceTiers: [], isDefault: false, custom: false, hidden: false, more: false, legacy: false,
  }));
  const acp = {
    ...fake, agentId: "acp-preview", name: "ACP", kind: "acp", efforts: [],
    models: [{
      modelId: "acp-model", name: "ACP Model", isDefault: true, custom: false, hidden: false, more: false, legacy: false,
      defaultEffort: "default", serviceTiers: [], efforts: ["default", "off"],
      effortNames: [{ id: "default", name: "Default" }, { id: "off", name: "Disabled" }],
    }, {
      modelId: "gateway/alpha", name: "Research Preview", isDefault: false, custom: false, hidden: false, more: false, legacy: false,
      efforts: ["low", "deep", "persistent"], effortNames: [{ id: "deep", name: "Think longer", description: "Spend more time on difficult tasks." }],
      serviceTiers: [{ id: "fast", name: "Fast" }],
    }],
  } satisfies AgentView;
  return [...live, { ...fake, agentId: "agy-preview", name: "Gemini", kind: "agy", models, efforts: [] }, acp];
}

function resolveSelection(agentId: string, modelId?: string, current?: ModelSelectionView): ModelSelectionView {
  if (agentId !== "agy-preview" && agentId !== "acp-preview") return pickerSelection(LOCAL, agentId, modelId, current);
  if (current?.agentId === agentId && (modelId === undefined || current.modelId === modelId)) return current;
  const agent = catalog().find((entry) => entry.agentId === agentId);
  const model = modelId === undefined ? agent?.models[0] : modelOf(agent, modelId);
  return { agentId, modelId: model?.modelId ?? "", effort: model?.defaultEffort ?? "", serviceTier: "" };
}

restoreLocale();
restoreTheme();
void boot();

mount(() => (
  <Window id="main" title={t("app.title")} minSize={{ width: 360, height: 480 }}>
    <View class="h-full w-full flex-col justify-between bg-background p-4">
      <View class="items-end">
        <View testID="harness-bubble" class="max-w-[86%] rounded-(--radius-bubble) bg-bubble px-3 py-2">
          <MessageText parts={messageParts(sample, LOCAL)} testID="harness-message" />
        </View>
      </View>
      <View class="flex-row justify-end">
        <ModelPicker
          envId={LOCAL}
          catalog={catalog()}
          testID="harness-menu"
          agentTestID="harness"
          resolveSelection={resolveSelection}
          selection={{ agentId: agent(), modelId: model(), effort: effort(), serviceTier: tier() }}
          permission={permission()}
          permissionCeiling="autoAcceptEdits"
          onChoose={(next) => {
            agent.set(next.agentId);
            model.set(next.modelId);
            effort.set(next.effort);
            tier.set(next.serviceTier);
          }}
          onPermission={(mode) => permission.set(mode)}
        />
      </View>
    </View>
  </Window>
));
