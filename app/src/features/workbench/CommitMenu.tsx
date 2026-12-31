import type { JSX } from "nsh";
import { t } from "nsh/i18n";
import { CopyMenu } from "../../shared/CopyMenu";
import { ContextMenu, MenuItem } from "../../ui/Menu";

export function CommitMenu(props: { sha: string; title: string; trigger: JSX.Element; open?: () => void }) {
  return (
    <ContextMenu trigger={props.trigger}>
      <If when={props.open}>
        {(open) => <MenuItem icon="diff" label={t("menu.viewChanges")} testID="commit-open" onSelect={() => open()()} />}
      </If>
      <CopyMenu entries={[{ what: "hash", text: () => props.sha }, { what: "title", text: () => props.title }]} />
    </ContextMenu>
  );
}
