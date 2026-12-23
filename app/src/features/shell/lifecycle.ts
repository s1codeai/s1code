import { platform } from "nsh";
import { Application, isAvailable, Tray } from "nsh/desktop";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { signal } from "nsh";
import { task, watch } from "../../lib/reactive";
import { confirmAndRun } from "../../shared/confirm";
import { closeSshTunnels, stopLocalForQuit } from "../../store/environments";
import { localOnline } from "../../store/session";
import { currentDaemonInfo } from "../settings/daemon";

const desktopExit = isAvailable && (platform.os === "windows" || platform.os === "macos");

function canStopLocal() {
  const info = currentDaemonInfo();
  return desktopExit && localOnline() && info !== null && !info.stopUnavailable;
}

export const quitApp = task(async () => {
  try {
    await closeSshTunnels();
  } finally {
    Application.quit();
  }
});

const stopping = signal(false);

export const quitCompletely = task(async () => {
  if (!canStopLocal()) return;
  const daemon = currentDaemonInfo();
  await confirmAndRun({
    title: t("desktop.quitAllTitle"),
    target: { icon: "laptop", name: desktopText("settings.env.thisMac") },
    body: t("desktop.quitAllBody"),
    action: t("desktop.quitAll"),
    destructive: true,
  }, async () => {
    if (!canStopLocal() || currentDaemonInfo() !== daemon) return { ok: true };
    stopping.set(true);
    try {
      const result = await stopLocalForQuit();
      if (result.ok) quitApp();
      return result;
    } finally {
      stopping.set(false);
    }
  });
});

export function installTray(show: () => void) {
  if (isAvailable && platform.os !== "web") {
    watch(() => true, () => Application.on("quitRequest", () => { void quitApp(); }));
  }
  if (platform.os !== "windows") return;
  watch(() => ({
    open: t("desktop.show"),
    quit: t("desktop.quit"),
    stop: t("desktop.quitAll"),
    available: canStopLocal(),
    stopping: stopping(),
    busy: quitCompletely.busy(),
  }), (state) => {
    Tray.set({
      tooltip: "s1code",
      onClick: show,
      menu: [
        { label: state.open, onSelect: show },
        { type: "separator" },
        { label: state.quit, disabled: state.stopping, onSelect: quitApp },
        { label: state.stop, disabled: state.busy || !state.available, onSelect: () => {
          show();
          void quitCompletely();
        } },
      ],
    });
  });
}
