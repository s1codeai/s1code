import { computed, effect, signal, untracked, View, type JSX, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { agents, projectOf, threads, type ProjectView } from "../../store/client";
import { composerSearch, workspaceCatalog, type WorkspaceCatalogView } from "../../store/workbench";
import { Chip } from "../../ui/Chip";
import { Frame } from "../../ui/Frame";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Popover } from "../../ui/Popover";
import { RichEditor, focus, insertContent } from "../../ui/RichEditor";
import { composerInset } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { modelName } from "../settings/common";
import { prefs } from "../settings/prefs";
import { draftFocusRequested, draftReferenceOffsets, openSettings, takeDraftFocus } from "../shell/state";
import { createComposerEditor } from "./editor";
import { MentionList } from "./MentionPanel";
import { modelSuggestions, pathSuggestion, slashSuggestions, threadSuggestions, type BuiltinCommand, type Suggestion } from "./mentions";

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

export type PlanControl = { active: boolean; onChange: (plan: boolean) => void };

export function ComposerBar(props: {
  project?: ProjectView;
  files?: boolean;
  agentId?: string;
  plan?: PlanControl;
  planID?: string;
  threadId?: string | null;
  sideCommand?: boolean;
  onClear?: () => void;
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
  accessory?: JSX.Element;
  controlsBelow?: boolean;
  controlsID?: string;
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
    contextOffsets: (text) => draftReferenceOffsets(props.threadId, text),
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
    const threadId = props.threadId;
    if (!threadId || !draftFocusRequested(threadId)) return;
    const frame = requestAnimationFrame(() => {
      if (takeDraftFocus(threadId)) editor.session.run(focus("end"));
    });
    return () => cancelAnimationFrame(frame);
  });
  effect(() => {
    const insertion = props.insertion;
    if (!insertion) return;
    untracked(() => {
      editor.session.insertContent(insertion.text);
      editor.session.focus();
    });
  });
  const catalogKey = computed(() => {
    const project = props.project;
    return project && props.agentId ? [project.envId, project.projectId, props.threadId ?? "", props.agentId].join("\n") : "";
  });
  const catalog = signal<WorkspaceCatalogView | null>(null);
  const catalogPending = signal(false);
  effect(() => {
    const key = catalogKey();
    const project = untracked(() => props.project);
    const agentId = untracked(() => props.agentId);
    const threadId = untracked(() => props.threadId ?? null);
    catalog.set(null);
    if (!key || !project || !agentId) return;
    let current = true;
    catalogPending.set(true);
    workspaceCatalog(project, threadId, agentId)
      .then((view) => {
        if (current && !view.error) catalog.set(view);
      })
      .catch(() => {})
      .finally(() => {
        if (current) catalogPending.set(false);
      });
    return () => {
      current = false;
    };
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
    if (key === "slash") {
      if (!catalogPending()) settle();
      return () => {
        current = false;
      };
    }
    const timer = setTimeout(async () => {
      if (project && props.files !== false) {
        const result = await composerSearch(project, threadId, needle).catch(() => null);
        if (current && result) paths.set(result.entries.filter((hit) => hit.kind === "file").map((hit) => pathSuggestion(hit.path)));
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
      const builtins: BuiltinCommand[] = [{ name: "model", detail: t("composer.cmd.model"), token: "" }];
      if (props.plan) {
        builtins.push(props.plan.active
          ? { name: "default", detail: t("composer.cmd.default"), token: "", atStartOnly: true }
          : { name: "plan", detail: t("composer.cmd.plan"), token: "", atStartOnly: true });
      }
      if (props.onClear) builtins.push({ name: "clear", detail: t("composer.cmd.clear"), token: "", atStartOnly: true });
      if (props.threadId && agents().find((agent) => agent.agentId === props.agentId)?.capabilities.compact) {
        builtins.push({ name: "compact", detail: t("composer.cmd.compact"), token: "/compact", atStartOnly: true });
      }
      if (props.sideCommand) {
        builtins.push({ name: "side", detail: t("composer.cmd.side"), token: "/side", atStartOnly: true });
        builtins.push({ name: "btw", detail: t("composer.cmd.btw"), token: "/btw", atStartOnly: true });
      }
      builtins.push({ name: "settings", detail: t("composer.cmd.settings"), token: "", atStartOnly: true });
      const found = catalog();
      return slashSuggestions({
        query: active.query,
        atStart: active.range.from === 1,
        builtins,
        commands: found?.commands ?? [],
        skills: found?.skills ?? [],
      });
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
    if (entry.key === "command-plan" && entry.kind === "command") props.plan?.onChange(true);
    if (entry.key === "command-default" && entry.kind === "command") props.plan?.onChange(false);
    if (entry.key === "command-clear" && entry.kind === "command") props.onClear?.();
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
          <If when={props.plan?.active}>
            <Chip
              testID={props.planID ?? "plan-mode"}
              label={t("composer.planMode")}
              accessibilityLabel={t("composer.cmd.default")}
              trailingIcon="close"
              tooltip={<Tip label={t("composer.cmd.default")} placement="top" />}
              onPress={() => props.plan?.onChange(false)}
            />
          </If>
          <If when={!props.controlsBelow}>
            {props.accessory}
            <View class="min-w-0 shrink">
              {props.picker(pickerOpen)}
            </View>
          </If>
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
      <If when={props.controlsBelow}>
        <View testID={props.controlsID} class="mt-1 h-6 w-full flex-row items-center justify-end gap-1" style={{ paddingHorizontal: composerInset }}>
          <View class="min-w-0 shrink">
            {props.picker(pickerOpen)}
          </View>
          {props.accessory}
        </View>
      </If>
    </View>
  );
}
