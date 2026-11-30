import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Shell } from "./src/features/shell/Shell";
import { restoreLocale } from "./src/i18n/locale";
import { bootScene } from "./src/store/client";
import { restoreTheme } from "./src/ui/appearance";

restoreLocale();
restoreTheme();
bootScene();

mount(() => (
  <Window id="main" title={t("app.title")} titleBar={{ style: "hidden", height: 44 }} minSize={{ width: 360, height: 480 }}>
    {Shell}
  </Window>
));
