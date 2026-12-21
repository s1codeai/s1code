import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { PickerRow } from "./src/features/composer/PickerParts";
import { restoreLocale } from "./src/i18n/locale";
import { restoreTheme } from "./src/ui/appearance";
import { ContextMenu, Menu, MenuItem, MenuSeparator, MenuTrigger, SubMenu, menuSheetShown } from "./src/ui/Menu";
import { Select } from "./src/ui/Select";
import { Txt } from "./src/ui/Txt";

const choice = signal("inherit");
const permission = signal("ask");

restoreLocale();
restoreTheme();

function Trigger(props: { label: string; testID: string }) {
  return <MenuTrigger variant="control" label={props.label} testID={props.testID} />;
}

const copy = {
  longValue: "An extremely long provider name that would never fit inside any menu row at all",
  longLabel: "Move this chat to the workspace that holds every experiment from last spring",
  long: "Long",
  chinese: "中文",
  chineseClose: "关闭",
  chineseCloseAll: "全部关闭",
  chineseLong: "把这个对话移到保存着去年春天所有实验记录与设计草稿的那个工作区里，并且保留它原来的标题、置顶状态、未读标记和全部子对话",
  aModelNameFarTooLongForItsRow: "A model name far too long for its row",
  askDetail: "Read-only runs freely, everything else asks first",
  askEveryTime: "Ask every time",
  auto: "Auto",
  autoDetail: "Edits and safe commands run, risky ones ask",
  callsEveryTool: "Calls every tool",
  close: "Close",
  closeAll: "Close all",
  context: "Context",
  copyPrLink: "Copy PR link",
  defaultMergeCommit: "Default · Squash and merge",
  defaultPermissions: "Default permissions",
  defaultProvider: "Default provider",
  done: "Done",
  fake: "Fake",
  first: "First",
  grouping: "Grouping",
  linked: "Linked",
  manageLinkedPullRequests: "Manage linked pull requests",
  markAllAsRead: "Mark all as read",
  mergeCommit: "Squash and merge",
  mergeMethod: "Merge method",
  needsAttention: "Needs attention",
  never: "Never",
  none: "none",
  openOnGithub: "Open on GitHub",
  options: "Options",
  plain: "Plain",
  profile: "Profile",
  second: "Second",
  separators: "Separators",
  sheet: "sheet",
  squash: "Squash and merge",
  status: "Status",
  tools: "Tools",
  unlink: "Unlink",
  useDefault: "Use default",
  workspace: "Workspace",
};

mount(() => (
  <Window id="main" title={t("app.title")} minSize={{ width: 360, height: 480 }}>
    <View class="h-full w-full gap-3 bg-background p-4">
      <View class="flex-row flex-wrap gap-2">
        <Menu label={copy.separators} trigger={<Trigger label={copy.separators} testID="rules-menu" />}>
          <If when={false}><MenuItem label={copy.never} /></If>
          <MenuSeparator testID="rule-lead" />
          <MenuItem label={copy.close} testID="rules-first" />
          <MenuSeparator testID="rule-keep" />
          <MenuSeparator testID="rule-double" />
          <MenuItem label={copy.closeAll} testID="rules-last" />
          <MenuSeparator testID="rule-trail" />
        </Menu>
        <Menu label={copy.linked} trigger={<Trigger label={copy.linked} testID="icons-menu" />}>
          <MenuItem label={copy.openOnGithub} icon="external" testID="icons-open" />
          <MenuItem label={copy.copyPrLink} icon="copy" testID="icons-copy" />
          <MenuSeparator />
          <MenuItem label={copy.unlink} testID="icons-unlink" />
        </Menu>
        <Menu label={copy.plain} trigger={<Trigger label={copy.plain} testID="plain-menu" />}>
          <MenuItem label={copy.first} testID="plain-first" />
          <MenuItem label={copy.second} testID="plain-second" />
        </Menu>
        <Menu label={copy.workspace} trigger={<Trigger label={copy.workspace} testID="value-menu" />}>
          <SubMenu label={copy.defaultProvider} icon="agent" value={copy.longValue} testID="value-long">
            <MenuItem label={copy.fake} />
          </SubMenu>
          <SubMenu label={copy.defaultProvider} icon="agent" value={copy.fake} testID="value-short">
            <MenuItem label={copy.fake} />
          </SubMenu>
        </Menu>
        <Menu label={copy.long} trigger={<Trigger label={copy.long} testID="long-menu" />}>
          <MenuItem label={copy.longLabel} testID="long-item" />
          <MenuItem label={copy.first} testID="long-short" />
          <MenuItem label={copy.unlink} hint={copy.manageLinkedPullRequests} testID="long-hint" />
        </Menu>
        <Menu label={copy.chinese} trigger={<Trigger label={copy.chinese} testID="chinese-menu" />}>
          <MenuItem label={copy.chineseClose} testID="chinese-close" />
          <MenuItem label={copy.chineseCloseAll} testID="chinese-close-all" />
        </Menu>
        <Menu label={copy.chinese} trigger={<Trigger label={copy.chinese} testID="chinese-long-menu" />}>
          <MenuItem label={copy.chineseLong} testID="chinese-long" />
        </Menu>
        <ContextMenu trigger={<View testID="context-target" class="h-7 px-2"><Txt>{copy.context}</Txt></View>}>
          <MenuItem label={copy.manageLinkedPullRequests} testID="context-manage" />
        </ContextMenu>
        <Select
          label={copy.defaultPermissions}
          testID="select-explained"
          value={permission()}
          onChange={(value) => permission.set(value)}
          options={[
            { value: "ask", label: copy.askEveryTime, description: copy.askDetail },
            { value: "auto", label: copy.auto, description: copy.autoDetail },
          ]}
        />
        <Select
          label={copy.mergeMethod}
          testID="select-inherited"
          value={choice()}
          onChange={(value) => choice.set(value)}
          options={[
            { value: "inherit", label: copy.useDefault, detail: copy.mergeCommit, short: copy.defaultMergeCommit },
            { value: "squash", label: copy.squash },
          ]}
        />
      </View>
      <View class="flex-row">
        <View class="w-[134px]" />
        <Menu label={copy.options} trigger={<Trigger label={copy.options} testID="drill-menu" />}>
          <MenuItem label={copy.grouping} testID="drill-grouping" />
          <SubMenu label={copy.status} testID="drill-status">
            <MenuItem label={copy.needsAttention} testID="drill-attention" closeOnSelect={false} />
            <MenuItem label={copy.done} testID="drill-done" closeOnSelect={false} />
          </SubMenu>
          <MenuSeparator />
          <MenuItem label={copy.markAllAsRead} testID="drill-read" />
        </Menu>
      </View>
      <View testID="sheet-state"><Txt>{menuSheetShown() ? copy.sheet : copy.none}</Txt></View>
      <View class="w-[360px] gap-1">
        <PickerRow testID="tip-fits" label={copy.profile} note={copy.fake} checked={false} tooltip={{ label: copy.profile, detail: copy.fake }} onPress={() => {}} />
        <PickerRow testID="tip-explains" label={copy.tools} note={copy.fake} checked={false} tooltip={{ label: copy.tools, detail: copy.callsEveryTool }} onPress={() => {}} />
      </View>
      <View class="w-[140px]">
        <PickerRow testID="tip-clipped" label={copy.aModelNameFarTooLongForItsRow} checked={false} tooltip={{ label: copy.aModelNameFarTooLongForItsRow }} onPress={() => {}} />
      </View>
    </View>
  </Window>
));
