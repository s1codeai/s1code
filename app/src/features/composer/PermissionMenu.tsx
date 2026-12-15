import { View } from "nsh";
import { t } from "nsh/i18n";
import type { PermissionMode } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { isNarrow } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { permissionHint, permissionIcons, permissionLabel, permissionModes, permissionTone, supportedMode } from "./permission";

export type PermissionMenuProps = {
  modes: PermissionMode[];
  mode: PermissionMode;
  ceiling?: PermissionMode;
  onChoose: (mode: PermissionMode) => void;
};

export function PermissionMenu(props: PermissionMenuProps) {
  const within = (mode: PermissionMode) => !props.ceiling || permissionModes.indexOf(mode) <= permissionModes.indexOf(props.ceiling);
  const shown = () => supportedMode(props.modes.filter(within), props.mode);
  const label = () => [t("composer.permission"), permissionLabel(shown())].join(", ");
  const none = () => (
    <Pressable testID="permission-menu" shape="round" label={t("composer.permission")} disabled
      tooltip={<Tip label={t("picker.noPermission")} placement="top" />} onPress={() => {}}>
      <Icon name="shield" size={14} tone="3" />
    </Pressable>
  );
  return (
    <View class="size-6 shrink-0">
      <If when={props.modes.length > 0} else={none()}><Menu
        label={t("composer.permission")}
        align="end"
        placement="top"
        width="wide"
        trigger={
          <MenuIconTrigger
            testID="permission-menu"
            icon={permissionIcons[shown()]}
            tone={permissionTone(shown())}
            size={24}
            iconSize={14}
            variant="round"
            label={label()}
            hitSlop={isNarrow() ? 10 : 0}
            tooltip={<Tip label={permissionLabel(shown())} placement="top" />}
          />
        }
      >
        <Each of={props.modes}>
          {(option) => (
            <MenuItem
              testID={`permission-${option()}`}
              checkable
              checked={shown() === option()}
              disabled={!within(option())}
              leading={<Icon name={permissionIcons[option()]} tone={permissionTone(option()) ?? "2"} />}
              label={permissionLabel(option())}
              description={within(option()) ? permissionHint(option()) : t("permission.childLimit")}
              onSelect={() => props.onChoose(option())}
            />
          )}
        </Each>
        <MenuSeparator />
        <MenuNote text={t("permission.inheritNote")} />
      </Menu></If>
    </View>
  );
}
