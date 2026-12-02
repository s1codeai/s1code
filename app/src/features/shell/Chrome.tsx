import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { LogoMark } from "../../ui/AppMark";
import { IconButton } from "../../ui/IconButton";
import { TitleBar } from "../../ui/TitleBar";
import { isNarrow, isWide } from "../../ui/layout";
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

export function SidebarHeader() {
  return (
    <View class="shrink-0 px-2" classList={{ "w-[260px]": isWide(), "w-[220px]": !isWide() && !isNarrow(), "w-full": isNarrow() }}>
      <TitleBar>
        <View testID="window-controls" class="min-w-0 flex-1 flex-row items-center gap-0.5">
          <View class="min-w-0 flex-1 flex-row items-center">
            <If when={isNarrow() || !sidebarCollapsed()}>
              <LogoMark testID="window-logo" />
            </If>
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
      </TitleBar>
    </View>
  );
}

export function MainTitleBar(props: { children?: JSX.Element }) {
  return (
    <View class="shrink-0 flex-row">
      <If when={!isNarrow()} else={<TitleBar><SidebarToggle testID="open-drawer" /></TitleBar>}>
        <If when={sidebarCollapsed()}><SidebarHeader /></If>
      </If>
      <View class="min-w-0 flex-1">
        <TitleBar>{props.children}</TitleBar>
      </View>
    </View>
  );
}
