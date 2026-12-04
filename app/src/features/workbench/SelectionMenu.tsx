import { t } from "nsh/i18n";
import { currentThread } from "../../store/client";
import { MenuItem } from "../../ui/Menu";
import { addToChat, addToSideChat, isSideChat, launcherBlocked } from "./actions";
import type { SelectionRecord } from "./selection";

export function SelectionMenu(props: { record: () => SelectionRecord | null; testID: string }) {
  return (
    <>
      <MenuItem
        label={t("files.addToChat")}
        testID={`${props.testID}-add-to-chat`}
        disabled={!props.record()}
        onSelect={() => {
          const record = props.record();
          if (record) addToChat(record);
        }}
      />
      <If when={!isSideChat(currentThread())}>
        <MenuItem
          label={t("context.addToSideChat")}
          testID={`${props.testID}-add-to-side-chat`}
          disabled={!props.record() || launcherBlocked("side") !== null}
          onSelect={() => {
            const record = props.record();
            if (record) void addToSideChat(record);
          }}
        />
      </If>
    </>
  );
}
