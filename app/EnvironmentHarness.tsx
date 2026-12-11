import { mount, Scroll, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { availability, cloud, local, remote } from "./EnvironmentFixtures";
import { EnvironmentsSection } from "./src/features/environments/EnvironmentsSection";
import { restoreLocale } from "./src/i18n/locale";
import { ConfirmHost } from "./src/shared/confirm";
import { restoreTheme } from "./src/ui/appearance";
import { Button } from "./src/ui/Button";
import { SettingRow } from "./src/ui/Setting";

restoreLocale();
restoreTheme();

export default mount(() => (
  <Window id="environment-harness" title={t("app.title")}>
    <Scroll class="h-full bg-background" contentClass="items-center">
      <View class="w-full max-w-[760px] p-6">
        <EnvironmentsSection
          local={local}
          remote={remote}
          cloud={cloud}
          relayAvailability={availability}
          localDetails={() => <SettingRow title={t("settings.env.thisMac")} description={t("settings.env.online")} />}
          add={<Button variant="outline" icon="plus" label={t("remote.add")} />}
        />
      </View>
      <ConfirmHost />
    </Scroll>
  </Window>
));
