import { t } from "nsh/i18n";
import { setSharing } from "../../store/environments";
import { LOCAL, localEnvironment } from "../../store/session";
import { SettingGroup } from "../../ui/Setting";
import { settingText, SwitchRow } from "../settings/rows";
import { type HostAccess, refreshed } from "./Access";
import { localEnvironmentAvailable, LocalEnvironmentRow } from "./LocalEnvironment";
import { useAim } from "./waySwitches";

const row = settingText("sharing.open", { envId: LOCAL, keywords: ["remote", "share", "access", "允许", "共享"] });

export const sharingRows = () => (localEnvironmentAvailable() && localEnvironment() ? [row] : []);

export function ComputerRole(props: { access?: HostAccess }) {
  const aim = useAim(() => props.access?.view());
  const open = () => aim.value() ?? props.access?.view()?.sharing;
  const save = async (enabled: boolean) => {
    aim.at(enabled);
    const result = await refreshed(setSharing(LOCAL, enabled));
    if (!result.ok) aim.miss();
    return result;
  };
  return (
    <If when={localEnvironmentAvailable()}>
      <SettingGroup testID="computer-role">
        <LocalEnvironmentRow />
        <If when={open() != null}>
          <SwitchRow entry={row} testID="sharing-switch" checked={open() === true} description={open() ? undefined : t("sharing.openOff")} save={save} />
        </If>
      </SettingGroup>
    </If>
  );
}
