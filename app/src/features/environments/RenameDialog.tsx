import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { renameEnvironment } from "../../store/environments";
import { environmentOf } from "../../store/session";
import type { RenameBlocked } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";

const MAX_NAME = 64;

const target = signal<string | null>(null);

export const openRenameDialog = (envId: string) => target.set(envId);

const blockedTexts: Record<RenameBlocked, () => string> = {
  notConnected: () => t("env.rename.notConnected"),
  hostTooOld: () => t("env.rename.hostTooOld"),
  noSettingsWrite: () => t("env.rename.noSettingsWrite"),
};

export function RenameDialog() {
  const draft = signal<string | null>(null);
  const failure = signal<string | null>(null);
  const env = () => {
    const id = target();
    return id ? environmentOf(id) : undefined;
  };
  const value = () => draft() ?? (env() ? machineName(env()) : "");
  const blocked = () => env()?.renameBlocked ?? null;
  const tooLong = () => value().trim().length > MAX_NAME;
  const status = (): Status | null => {
    const reason = blocked();
    if (reason) return warningStatus(blockedTexts[reason](), { testID: "env-rename-blocked" });
    return errorStatus(tooLong() ? t("env.rename.tooLong", { max: MAX_NAME }) : failure());
  };
  const close = () => {
    target.set(null);
    draft.set(null);
    failure.set(null);
  };
  const save = task(async () => {
    const id = target();
    if (!id || blocked() !== null || tooLong()) return;
    failure.set(null);
    const result = await renameEnvironment(id, value()).catch(() => null);
    if (result?.ok) close();
    else failure.set(failureText(result?.code));
  });
  return (
    <Dialog
      testID="env-rename-dialog"
      open={target() !== null}
      title={t("env.rename.title")}
      dismissLabel={t("common.cancel")}
      busy={save.busy()}
      onSubmit={() => void save()}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      actions={
        <Button
          variant="solid"
          label={t("env.rename.save")}
          busy={save.busy()}
          disabled={save.busy() || blocked() !== null || tooLong()}
          onPress={() => void save()}
          testID="env-rename-save"
        />
      }
    >
      <View class="gap-1.5">
        <Txt size="small" tone="3">{t("env.rename.name")}</Txt>
        <TextField
          testID="env-rename-input"
          label={t("env.rename.name")}
          placeholder={t("env.rename.placeholder")}
          value={value()}
          width="full"
          autoFocus
          disabled={blocked() !== null || save.busy()}
          onEdit={(next) => draft.set(next)}
        />
        <StatusLine status={status()} hint={t("env.rename.hint")} />
      </View>
    </Dialog>
  );
}
