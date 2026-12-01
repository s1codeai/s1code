import { View } from "nsh";
import { t } from "nsh/i18n";
import { LogoMark } from "../../ui/AppMark";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { sidebarCollapsed } from "../sidebar/view";
import { canBack, canForward, goBack, goForward, toggleSidebar } from "./navigation";

function SidebarToggle(props: { testID: string }) {
  const label = () => (isNarrow() ? t("top.openSidebar") : sidebarCollapsed() ? t("chrome.showSidebar") : t("chrome.hideSidebar"));
  return (
    <IconButton
      icon="sidebar"
      label={label()}
      tooltip={<Tip label={label()} shortcut="mod+b" placement="bottom" />}
      onPress={toggleSidebar}
      testID={props.testID}
    />
  );
}

export function WindowControls() {
  return (
    <View testID="window-controls" class="shrink-0 flex-row items-center gap-0.5">
      <View class="px-1.5">
        <LogoMark testID="window-logo" />
      </View>
      <SidebarToggle testID="toggle-sidebar" />
      <IconButton
        icon="chevron-left"
        label={t("chrome.back")}
        tooltip={<Tip label={t("chrome.back")} shortcut="mod+[" placement="bottom" />}
        disabled={!canBack()}
        onPress={goBack}
        testID="nav-back"
      />
      <IconButton
        icon="chevron-right"
        label={t("chrome.forward")}
        tooltip={<Tip label={t("chrome.forward")} shortcut="mod+]" placement="bottom" />}
        disabled={!canForward()}
        onPress={goForward}
        testID="nav-forward"
      />
    </View>
  );
}

export function MainBarLead() {
  return (
    <If when={!isNarrow()} else={<SidebarToggle testID="open-drawer" />}>
      <If when={sidebarCollapsed()}>
        <WindowControls />
      </If>
    </If>
  );
}
