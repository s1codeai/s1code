import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { MenuItem } from "../../ui/Menu";
import { addToChat, addToSideChat, isSideChat, launcherBlocked } from "./actions";
import type { SelectionRecord } from "./selection";

export function selectionActions(record: () => SelectionRecord | null) {
  const disabled = !record();
  const actions = [{
    id: "add-to-chat",
    label: t("files.addToChat"),
    disabled,
    onSelect: () => {
      const value = record();
      if (value) addToChat(value);
    },
  }];
  if (!isSideChat(currentThread())) {
    actions.push({
      id: "add-to-side-chat",
      label: t("context.addToSideChat"),
      disabled: disabled || launcherBlocked("side") !== null,
      onSelect: () => {
        const value = record();
        if (value) void addToSideChat(value);
      },
    });
  }
  return actions;
}

export function SelectionMenu(props: { record: () => SelectionRecord | null; testID: string }) {
  return (
    <Each of={selectionActions(props.record)} key={(action) => action.id}>
      {(action) => <MenuItem label={action().label} testID={`${props.testID}-${action().id}`} disabled={action().disabled} onSelect={action().onSelect} />}
    </Each>
  );
}
