import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { setWindowFocused } from "./src/lib/windowFocus";
import { Button } from "./src/ui/Button";
import { showToast, ToastHost } from "./src/ui/Toast";

const labels = { show: "Show toast", focus: "Focus", blur: "Blur" };

mount(() => (
  <Window id="toast-test" title={t("app.title")}>
    <View class="flex-1 gap-2 p-4">
      <Button label={labels.show} testID="show-toast" onPress={() => showToast(() => t("toast.copied"), { tone: "success" })} />
      <Button label={labels.blur} testID="blur-window" onPress={() => setWindowFocused(false)} />
      <Button label={labels.focus} testID="focus-window" onPress={() => setWindowFocused(true)} />
      <ToastHost />
    </View>
  </Window>
));
