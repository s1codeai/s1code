import { platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { cancelPairing, confirmPairing, previewPairing } from "../../store/environments";
import type { PairingPreview } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { showToast } from "../../ui/Toast";
import { pairDialogOpen } from "./actions";

type Preview = PairingPreview & { attemptId: string };

const defaultDeviceName = () => (platform.os === "web" ? t("remote.pair.webDevice") : t("remote.pair.appDevice"));

export function PairDialogHost() {
  const link = signal("");
  const deviceName = signal("");
  const preview = signal<Preview | null>(null);
  const error = signal<string | null>(null);
  const busy = signal(false);
  const reset = () => {
    link.set("");
    deviceName.set("");
    preview.set(null);
    error.set(null);
  };
  const abandon = () => {
    const attempt = preview();
    if (attempt) cancelPairing(attempt.attemptId);
    preview.set(null);
  };
  const close = () => {
    if (busy()) return;
    abandon();
    pairDialogOpen.set(false);
    reset();
  };
  const run = async (step: () => Promise<void>) => {
    busy.set(true);
    error.set(null);
    try {
      await step();
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const inspect = () => run(async () => {
    const found = await previewPairing(link());
    if (found.code || !found.attemptId) {
      error.set(failureText(found.code));
      return;
    }
    preview.set({ ...found, attemptId: found.attemptId });
    deviceName.set(defaultDeviceName());
  });
  const connect = (attempt: Preview) => run(async () => {
    const result = await confirmPairing(attempt.attemptId, deviceName() || defaultDeviceName());
    if (!result.ok) {
      error.set(failureText(result.code));
      return;
    }
    const name = attempt.label ?? attempt.origin ?? "";
    preview.set(null);
    busy.set(false);
    close();
    showToast(() => t("remote.pair.connected", { name }));
  });
  const back = () => {
    if (busy()) return;
    abandon();
    error.set(null);
  };
  return (
    <Dialog
      testID="pair-dialog"
      open={pairDialogOpen()}
      title={preview() ? t("remote.pair.confirmTitle") : t("remote.pair.title")}
      closeLabel={t("common.close")}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      actions={
        <If
          when={preview()}
          else={
            <>
              <Button label={t("common.cancel")} disabled={busy()} onPress={close} testID="pair-cancel" />
              <Button
                variant="solid"
                label={t("remote.pair.continue")}
                busy={busy()}
                disabled={busy() || link().trim() === ""}
                onPress={() => void inspect()}
                testID="pair-continue"
              />
            </>
          }
        >
          {(attempt) => (
            <>
              <Button label={t("remote.pair.back")} disabled={busy()} onPress={back} testID="pair-back" />
              <Button
                variant="solid"
                label={t("remote.pair.connect")}
                busy={busy()}
                disabled={busy()}
                onPress={() => void connect(attempt())}
                testID="pair-connect"
              />
            </>
          )}
        </If>
      }
    >
      <View class="gap-2">
        <If
          when={preview()}
          else={
            <TextField
              testID="pair-link"
              label={t("remote.pair.link")}
              placeholder={t("remote.pair.linkPlaceholder")}
              value={link()}
              mono
              width="full"
              autoFocus
              submitOnly
              onEdit={(value) => {
                link.set(value);
                error.set(null);
              }}
              onCommit={() => void inspect()}
            />
          }
        >
          {(attempt) => (
            <>
              <View testID="pair-preview" class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 px-2.5 py-2">
                <Icon name="cloud" size={14} tone="3" />
                <View class="min-w-0 flex-1">
                  <Txt weight="medium" lines={1} shrink>{attempt().label ?? attempt().origin ?? ""}</Txt>
                  <If when={attempt().origin}>
                    {(origin) => <Txt size="code" tone="3" lines={1} shrink>{origin()}</Txt>}
                  </If>
                </View>
              </View>
              <TextField
                testID="pair-device-name"
                label={t("remote.pair.deviceName")}
                placeholder={defaultDeviceName()}
                value={deviceName()}
                width="full"
                submitOnly
                onEdit={(value) => deviceName.set(value)}
                onCommit={() => void connect(attempt())}
              />
            </>
          )}
        </If>
        <If
          when={error()}
          else={<Txt size="small" tone="3">{preview() ? t("remote.pair.deviceHint") : t("remote.pair.linkHint")}</Txt>}
        >
          {(message) => <Txt testID="pair-error" size="small" tone="destructive">{message()}</Txt>}
        </If>
      </View>
    </Dialog>
  );
}
