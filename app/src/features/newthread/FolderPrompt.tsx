import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { folderFailure, folderPromptEnv, openFolderPath } from "./actions";

export function FolderPromptHost() {
  const path = signal("");
  const error = signal<string | null>(null);
  const busy = signal(false);
  const close = () => {
    if (busy()) return;
    folderPromptEnv.set(null);
    path.set("");
    error.set(null);
  };
  const submit = async () => {
    if (busy() || path().trim() === "") return;
    busy.set(true);
    error.set(null);
    try {
      const result = await openFolderPath(path());
      if (result.ok) {
        busy.set(false);
        close();
      } else error.set(folderFailure(result.code));
    } catch {
      error.set(folderFailure(null));
    } finally {
      busy.set(false);
    }
  };
  return (
    <Dialog
      testID="folder-prompt"
      open={folderPromptEnv() !== null}
      title={t("sidebar.openWorkspace")}
      busy={busy()}
      dismissLabel={t("common.cancel")}
      dismissTestID="folder-prompt-cancel"
      onOpenChange={(open) => {
        if (!open) close();
      }}
      onSubmit={() => void submit()}
      actions={
        <Button
          variant="solid"
          label={t("new.openFolder")}
          keys="enter"
          busy={busy()}
          disabled={busy() || path().trim() === ""}
          onPress={() => void submit()}
          testID="folder-prompt-open"
        />
      }
    >
      <View class="gap-2">
        <View class="min-w-0 flex-row">
        <TextField
          testID="folder-prompt-path"
          label={t("new.folderPath")}
          placeholder={t("new.folderPlaceholder")}
          value={path()}
          mono
          width="full"
          autoFocus
          submitOnly
          onEdit={(value) => {
            path.set(value);
            error.set(null);
          }}
          onCommit={() => void submit()}
        />
        </View>
        <If when={error()} else={<Txt size="small" tone="3">{t("new.folderPathHint")}</Txt>}>
          {(message) => (
            <Txt testID="folder-prompt-error" size="small" tone="destructive">
              {message()}
            </Txt>
          )}
        </If>
      </View>
    </Dialog>
  );
}
