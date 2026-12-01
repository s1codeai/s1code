import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { ModelPicker } from "./src/features/composer/ModelPicker";
import { messageParts } from "./src/features/thread/Bubble";
import { restoreLocale } from "./src/i18n/locale";
import { boot, type PermissionMode } from "./src/store/client";
import { restoreTheme } from "./src/ui/appearance";
import { MessageText } from "./src/ui/MessageText";

const sample =
  "Hand the parser fix to model:claude/fable then compare with model:codex/gpt-6.2-astra and see [fix parser](s1-context://v1/thread/thr_01M8NRCKEAZ7TJ9G0XFS87NAN3). Unknown: model:claude/claude-nope";

const agent = signal("claude");
const model = signal("fable");
const effort = signal("high");
const permission = signal<PermissionMode>("approvalRequired");

restoreLocale();
restoreTheme();
void boot();

mount(() => (
  <Window id="main" title={t("app.title")} minSize={{ width: 360, height: 480 }}>
    <View class="h-full w-full flex-col justify-between bg-background p-4">
      <View class="items-end">
        <View testID="harness-bubble" class="max-w-[86%] rounded-(--radius-bubble) bg-bubble px-3 py-2">
          <MessageText parts={messageParts(sample)} testID="harness-message" />
        </View>
      </View>
      <View class="flex-row justify-end">
        <ModelPicker
          testID="harness-menu"
          agentId={agent()}
          model={model()}
          effort={effort()}
          permission={permission()}
          permissionCeiling="autoAcceptEdits"
          agentLocked={false}
          onAgent={(id) => {
            agent.set(id);
            model.set("");
            effort.set("");
          }}
          onModel={(nextModel, nextEffort) => {
            model.set(nextModel);
            effort.set(nextEffort);
          }}
          onPermission={(mode) => permission.set(mode)}
        />
      </View>
    </View>
  </Window>
));
