import { computed, effect, signal, untracked, View, type JSX, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { agents, projectOf, threads, type ProjectView } from "../../store/client";
import { composerSearch } from "../../store/workbench";
import { Frame } from "../../ui/Frame";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Popover } from "../../ui/Popover";
import { RichEditor, insertContent } from "../../ui/RichEditor";
import { Tip } from "../../ui/Tip";
import { modelName } from "../settings/common";
import { prefs } from "../settings/prefs";
import { openSettings } from "../shell/state";
import { createComposerEditor } from "./editor";
import { MentionList } from "./MentionPanel";
import { modelSuggestions, pathSuggestion, threadSuggestions, type Suggestion } from "./mentions";

function PlusButton(props: { testID: string; onReference: () => void }) {
  return (
    <View class="size-6 shrink-0">
      <Menu
        testID={props.testID}
        label={t("composer.add")}
        placement="top"
        hitSlop={10}
        trigger={<MenuIconTrigger icon="plus" size={24} iconSize={14} variant="round" testID={props.testID} />}
      >
        <MenuItem label={t("composer.addFiles")} disabled />
        <MenuItem label={t("composer.referenceFile")} onSelect={props.onReference} />
      </Menu>
    </View>
  );
}

function SendButton(props: { busy: boolean; disabled: boolean; testID: string; stopTestID?: string; onSend: () => void; onStop?: () => void }) {
  return (
    <If
      when={props.busy}
      else={
        <IconButton
          icon="arrow-up"
          variant="solid"
          size={24}
          iconSize={14}
          label={t("composer.send")}
          tooltip={<Tip label={t("composer.send")} shortcut={prefs().sendKey === "mod-enter" ? "mod+enter" : "enter"} placement="top" />}
          disabled={props.disabled}
          onPress={props.onSend}
          testID={props.testID}
        />
      }
    >
      <IconButton icon="stop" variant="solid" size={24} iconSize={14} label={t("composer.stop")} onPress={() => props.onStop?.()} testID={props.stopTestID ?? "stop"} />
    </If>
  );
}

export function ComposerBar(props: {
  project?: ProjectView;
  threadId?: string | null;
  sideCommand?: boolean;
  inputID: string;
  barID: string;
  plusID: string;
  sendID: string;
  stopID?: string;
  attachments: boolean;
  draft: string;
  placeholder: string;
  busy?: boolean;
  disabled: boolean;
  autoFocus?: boolean;
  roomy?: boolean;
  insertion?: { id: number; text: string };
  onChange: (text: string) => void;
  onSend: (text: string) => void;
  onStop?: () => void;
  picker: (open: Signal<boolean>) => JSX.Element;
}) {
  const stacked = signal(false);
  const highlighted = signal(0);
  const width = signal(0);
  const pickerOpen = signal(false);
  const tall = () => props.roomy === true || stacked();
  const editor = createComposerEditor({
    modelLabel: (id, model) => modelName(agents().find((agent) => agent.agentId === id), model),
    onChange: (text) => {
      props.onChange(text);
      highlighted.set(0);
    },
    onSend: () => submit(),
  });
  let wrappedAt: number | undefined;
  effect(() => {
    const text = props.draft;
    editor.load(text);
    if (text.includes("\n")) stacked.set(true);
    else if (wrappedAt === undefined || text.length < wrappedAt || !text) {
      wrappedAt = undefined;
      stacked.set(false);
    }
  });
  effect(() => editor.setSendKey(prefs().sendKey));
  effect(() => {
    const insertion = props.insertion;
    if (!insertion) return;
    untracked(() => {
      editor.session.insertContent(insertion.text);
      editor.session.focus();
    });
  });
  const trigger = computed(() => editor.mention()?.open ? editor.mention()?.key : undefined);
  const query = computed(() => editor.mention()?.query ?? "");
  const paths = signal<Suggestion[]>([]);
  effect(() => {
    const key = trigger();
    const needle = query();
    const project = props.project;
    const threadId = props.threadId ?? null;
    paths.set([]);
    if (!key) return;
    let current = true;
    const settle = () => {
      const active = editor.mention();
      if (current && active?.key === key && active.query === needle && !suggestions().length) editor.closeList();
    };
    const timer = setTimeout(async () => {
      if (project) {
        const skills = key === "slash";
        const result = await composerSearch(project, threadId, needle, skills).catch(() => null);
        if (current && result) {
          const matches = result.entries.filter((hit) => hit.kind === "file" && (!skills || hit.path.endsWith("/SKILL.md")));
          paths.set(matches.map((hit) => pathSuggestion(hit.path, skills)));
        }
      }
      settle();
    }, 100);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });
  const suggestions = computed((): Suggestion[] => {
    const active = editor.mention();
    if (!active?.open) return [];
    if (active.key === "slash") {
      const commands = [
        { name: "model", detail: t("settings.page.models"), token: "" },
        { name: "settings", detail: t("nav.settings"), token: "" },
      ];
      if (props.sideCommand && active.range.from === 1) {
        for (const name of ["side", "btw"]) commands.push({ name, detail: t("workbench.sideChat"), token: "/" + name });
      }
      const matches = commands.filter((cmd) => cmd.name.startsWith(active.query.toLowerCase()));
      return [
        ...matches.map((cmd): Suggestion => ({
          kind: "command", key: "command-" + cmd.name, label: "/" + cmd.name, detail: cmd.detail, token: cmd.token,
        })),
        ...paths(),
      ];
    }
    return [
      ...threadSuggestions(
        threads().map((thread) => ({ threadId: thread.threadId, title: thread.title, workspace: projectOf(thread)?.name })),
        active.query,
        props.threadId ?? undefined,
      ),
      ...modelSuggestions(agents(), active.query),
      ...paths(),
    ];
  });
  const choose = (entry: Suggestion) => {
    editor.choose(entry);
    highlighted.set(0);
    if (entry.key === "command-model" && entry.kind === "command") pickerOpen.set(true);
    if (entry.key === "command-settings" && entry.kind === "command") openSettings();
  };
  const listOpen = () => suggestions().length > 0;
  const submit = () => {
    if (editor.session.composing) return;
    const entry = suggestions()[highlighted()];
    if (entry) choose(entry);
    else if (!props.disabled) props.onSend(editor.text());
  };
  effect(() => {
    const { key, count } = editor.captured();
    if (!count) return;
    untracked(() => {
      const entries = suggestions();
      if (!entries.length) {
        if (key === "Enter" && prefs().sendKey === "enter") submit();
        return;
      }
      if (key === "ArrowUp" || key === "ArrowDown") {
        const step = key === "ArrowDown" ? 1 : -1;
        highlighted.set((highlighted() + step + entries.length) % entries.length);
      } else if (key === "Tab" || key === "Enter") {
        const entry = entries[highlighted()];
        if (entry) choose(entry);
      }
    });
  });
  return (
    <View class="relative w-full" onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <View class="absolute left-0 top-0">
        <Popover open={listOpen()} placement="top" trigger={<View class="size-px" />} onOpenChange={(open) => { if (!open) editor.closeList(); }}>
          <MentionList width={width()} suggestions={suggestions()} highlighted={highlighted()} onChoose={choose} />
        </Popover>
      </View>
      <Frame kind={tall() ? "composer-stacked" : "composer"} testID={props.barID}>
        <View
          class="min-w-0"
          classList={{ "flex-1": !tall(), "mb-2 w-full pr-1": tall() }}
          style={tall() ? undefined : { marginLeft: props.attachments ? 28 : 0 }}
        >
          <RichEditor
            editor={editor.session}
            testID={props.inputID}
            placeholder={props.placeholder}
            autoFocus={props.autoFocus}
            hasAttachmentButton={props.attachments === true}
            stacked={tall()}
            roomy={props.roomy}
            onContentSizeChange={({ contentSize }) => {
              if (contentSize.height > 32 && !tall() && props.draft) {
                wrappedAt = props.draft.length;
                stacked.set(true);
              }
            }}
          />
        </View>
        <If when={props.attachments}>
          <View class="absolute bottom-2 left-2 shrink-0">
            <PlusButton testID={props.plusID} onReference={() => {
              editor.session.run(insertContent({ type: "text", text: editor.text() ? " @" : "@" }));
              editor.session.focus();
            }} />
          </View>
        </If>
        <View
          class="min-w-0 shrink-0 flex-row items-center justify-end gap-1"
          classList={{
            "max-w-[35%]": !tall(),
            "max-w-full self-end pr-2": tall(),
            "pl-10": tall() && props.attachments === true,
            "pl-2": tall() && props.attachments !== true,
          }}
        >
          <View class="min-w-0 shrink">
            {props.picker(pickerOpen)}
          </View>
          <SendButton
            busy={props.busy === true}
            disabled={props.disabled}
            testID={props.sendID}
            stopTestID={props.stopID}
            onSend={submit}
            onStop={props.onStop}
          />
        </View>
      </Frame>
    </View>
  );
}
