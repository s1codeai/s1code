import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { LogoMark, WORDMARK_WIDTH } from "../../ui/AppMark";
import { IconButton } from "../../ui/IconButton";
import { TitleBar } from "../../ui/TitleBar";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { sidebarCollapsed, sidebarWidth } from "../sidebar/view";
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

export function SidebarHeader(props: { settings?: boolean }) {
  const available = signal(0);
  return (
    <TitleBar sidebar>
      <View class="min-w-0 flex-1 overflow-hidden" onLayout={({ bounds }) => available.set(bounds.size.width)}>
        <If when={available() >= 16}>
          <LogoMark testID="window-logo" symbolOnly={available() < WORDMARK_WIDTH || (!isNarrow() && sidebarWidth() < 240)} />
        </If>
      </View>
      <If when={!props.settings}><WindowControls /></If>
    </TitleBar>
  );
}

export function MainTitleBar(props: { children?: JSX.Element }) {
  return (
    <TitleBar>
      <If when={isNarrow()} else={<If when={sidebarCollapsed()}><WindowControls /></If>}>
        <SidebarToggle testID="open-drawer" />
      </If>
      {props.children}
    </TitleBar>
  );
}
