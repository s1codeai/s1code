import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { LogoMark } from "../../ui/AppMark";
import { IconButton } from "../../ui/IconButton";
import { TitleBar } from "../../ui/TitleBar";
import { isNarrow, isWide } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { workbenchOpen } from "../../shared/panes";
import { sidebarCollapsed } from "../sidebar/view";
import { canBack, canForward, goBack, goForward, sidebarShown, toggleSidebar } from "./navigation";
import { shortcuts } from "../../shared/shortcuts";

function SidebarToggle(props: { testID: string }) {
  const label = () => {
    if (isNarrow()) return t("top.openSidebar");
    return sidebarCollapsed() ? t("chrome.showSidebar") : t("chrome.hideSidebar");
  };
  return (
    <IconButton
      icon={sidebarShown() ? "sidebar-on" : "sidebar"}
      label={label()}
      tooltip={<Tip label={label()} shortcut={shortcuts.toggleSidebar} placement="bottom" />}
      onPress={toggleSidebar}
      testID={props.testID}
    />
  );
}

function WindowControls() {
  return (
    <View testID="window-controls" class="shrink-0 flex-row items-center gap-0.5">
      <SidebarToggle testID="toggle-sidebar" />
      <IconButton
        icon="chevron-left"
        label={t("chrome.back")}
        tooltip={<Tip label={t("chrome.back")} shortcut={shortcuts.back} placement="bottom" />}
        disabled={!canBack()}
        onPress={goBack}
        testID="nav-back"
      />
      <IconButton
        icon="chevron-right"
        label={t("chrome.forward")}
        tooltip={<Tip label={t("chrome.forward")} shortcut={shortcuts.forward} placement="bottom" />}
        disabled={!canForward()}
        onPress={goForward}
        testID="nav-forward"
      />
    </View>
  );
}

export function SidebarHeader(props: { settings?: boolean }) {
  return (
    <TitleBar sidebar left right={props.settings === true && isNarrow()}>
      <View class="min-w-0 flex-1">
        <LogoMark testID="window-logo" />
      </View>
      <If when={!props.settings}><WindowControls /></If>
    </TitleBar>
  );
}

export function MainTitleBar(props: { children?: JSX.Element; besideWorkbench?: boolean; left?: boolean; right?: boolean; height?: number }) {
  const leads = () => props.left ?? true;
  return (
    <TitleBar height={props.height} left={leads() && (isNarrow() || sidebarCollapsed())} right={props.right ?? !(props.besideWorkbench && isWide() && workbenchOpen())}>
      <If when={leads()}>
        <If when={isNarrow()} else={<If when={sidebarCollapsed()}><WindowControls /></If>}>
          <SidebarToggle testID="open-drawer" />
        </If>
      </If>
      {props.children}
    </TitleBar>
  );
}
