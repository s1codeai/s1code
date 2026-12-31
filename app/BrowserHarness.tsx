import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { local, remote } from "./EnvironmentFixtures";
import { MachineMenu } from "./src/features/workbench/browser/MachineMenu";
import { restoreLocale } from "./src/i18n/locale";
import { restoreTheme } from "./src/ui/appearance";
import { BrowserAddress } from "./src/ui/BrowserControls";
import { MenuItem } from "./src/ui/Menu";
import { Txt } from "./src/ui/Txt";

restoreLocale();
restoreTheme();

const permissions: NonNullable<typeof local.permissions> = {
  settingsWrite: true, providersManage: true, maintain: true, operate: true, browser: true, previewForward: true, hostBrowser: true, accessRead: true, accessWrite: true, relayRead: true, terminalOperate: true, filesRead: true, diagnostics: true,
};
const machines = [local, ...remote.map((env) => env.envId === "studio" ? { ...env, permissions } : env),
  { ...local, envId: "viewer", label: "Viewer", kind: "remote" as const, permissions: { ...permissions, previewForward: false } }];
const machine = signal("local");
const mapped = () => machine() === "studio" ? "127.0.0.1:52000" : undefined;

export default mount(() => (
  <Window id="browser-harness" title={t("app.title")}>
    <View class="h-full bg-background p-6">
      <View class="w-[600px] flex-row items-center gap-1">
        <BrowserAddress url="http://localhost:3000/review" disabled={false} focus={() => {}} navigate={() => {}}
          items={<MenuItem icon="copy" label={t("browser.copy")} />}
          machine={<MachineMenu machine={machine()} machines={machines} compact={false} mapped={mapped()}
            note={mapped() ? t("browser.forwarded", { address: mapped() ?? "" }) : undefined} choose={machine.set} />} />
      </View>
      <View testID="chosen"><Txt>{machine()}</Txt></View>
    </View>
  </Window>
));
