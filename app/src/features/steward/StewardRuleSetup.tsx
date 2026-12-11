import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { toggled } from "../../lib/collections";
import { task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { configureSteward, interpretSteward, localTimezone } from "../../store/steward";
import type {
  ProposalActionKindView,
  StewardBriefingModeView,
  StewardParserModeView,
  StewardReportScheduleView,
  StewardStateView,
  StewardWatchCategoryView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import {
  parserModeLabels,
  reportScheduleSummary,
  STEWARD_PRESETS,
  WATCH_CATEGORIES,
  watchCategoryLabels,
  type StewardPreset,
} from "./stewardPresentation";

export function StewardRuleSetup(props: {
  envId: string;
  projectId: string;
  initialInstruction?: string | null;
  online: boolean;
  busy: boolean;
  presetBehavior: "preview" | "apply";
  applyLabel: string;
  testIDPrefix: string;
  onApplied?: (state: StewardStateView) => void;
  onError?: (message: string | null) => void;
}) {
  const instruction = signal(props.initialInstruction ?? "");
  const previewOpen = signal(false);
  const selectedCategories = signal<Set<StewardWatchCategoryView>>(new Set());
  const selectedSchedule = signal<StewardReportScheduleView | null>(null);
  const selectedIdleMinutes = signal(30);
  const selectedAutoApprove = signal<ProposalActionKindView[]>([]);
  const selectedBriefingMode = signal<StewardBriefingModeView>("deterministic");
  const selectedDirectives = signal<string[]>([]);
  const parserMode = signal<StewardParserModeView | null>(null);

  watch(() => `${props.envId}/${props.projectId}:${props.initialInstruction ?? ""}`, () => {
    const initial = props.initialInstruction ?? "";
    if (!previewOpen() && initial !== instruction()) instruction.set(initial);
  });

  const busy = () => props.busy || parse.busy() || apply.busy();

  const applyConfiguration = async (
    text: string,
    categories: StewardWatchCategoryView[],
    idleMinutes: number,
    schedule: StewardReportScheduleView | null,
    briefingMode: StewardBriefingModeView,
    autoApprove: ProposalActionKindView[],
    directives: string[],
  ) => {
    props.onError?.(null);
    const updated = await configureSteward(props.envId, props.projectId, {
      enabled: true,
      instruction: text.trim() || undefined,
      watchCategories: categories,
      idleThresholdMinutes: idleMinutes,
      reportSchedule: schedule ?? undefined,
      clearReportSchedule: schedule === null ? true : undefined,
      timezone: localTimezone(),
      briefingMode,
      autoApprove,
      soulDirectives: directives,
    });
    if (!updated.ok) {
      props.onError?.(failureText(updated.code));
      return;
    }
    previewOpen.set(false);
    props.onApplied?.(updated);
  };

  const parse = task(async () => {
    const raw = instruction().trim();
    if (!raw) return;
    props.onError?.(null);
    const preview = await interpretSteward(props.envId, props.projectId, raw, localTimezone());
    if (!preview.ok) {
      props.onError?.(failureText(preview.code));
      return;
    }
    selectedCategories.set(new Set(preview.watchCategories));
    selectedSchedule.set(preview.reportSchedule ?? null);
    selectedIdleMinutes.set(preview.idleThresholdMinutes);
    selectedAutoApprove.set(preview.autoApprove);
    selectedBriefingMode.set(preview.briefingMode);
    selectedDirectives.set(preview.soulDirectives);
    parserMode.set(preview.parserMode);
    previewOpen.set(true);
  });

  const apply = task(async () => {
    await applyConfiguration(
      instruction(),
      [...selectedCategories()],
      selectedIdleMinutes(),
      selectedSchedule(),
      selectedBriefingMode(),
      selectedAutoApprove(),
      selectedDirectives(),
    );
  });

  const pickPreset = task(async (preset: StewardPreset) => {
    const text = preset.instruction();
    instruction.set(text);
    selectedCategories.set(new Set(preset.watchCategories));
    selectedSchedule.set(preset.reportSchedule);
    selectedIdleMinutes.set(preset.idleThresholdMinutes);
    selectedAutoApprove.set(preset.autoApprove);
    selectedBriefingMode.set(preset.briefingMode);
    selectedDirectives.set(preset.soulDirectives);
    parserMode.set("ruleFallback");
    if (props.presetBehavior === "apply") {
      await applyConfiguration(
        text,
        preset.watchCategories,
        preset.idleThresholdMinutes,
        preset.reportSchedule,
        preset.briefingMode,
        preset.autoApprove,
        preset.soulDirectives,
      );
      return;
    }
    previewOpen.set(true);
  });

  return (
    <View class="gap-2.5">
      <View class="flex-row items-center gap-2">
        <TextField
          testID={`${props.testIDPrefix}-instruction`}
          label={t("steward.setup.label")}
          placeholder={t("steward.setup.placeholder")}
          value={instruction()}
          width="full"
          disabled={!props.online || busy()}
          onEdit={instruction.set}
        />
        <Button
          testID={`${props.testIDPrefix}-parse`}
          label={t("steward.setup.parse")}
          variant="outline"
          busy={parse.busy()}
          disabled={!props.online || busy() || !instruction().trim()}
          onPress={() => void parse()}
        />
      </View>
      <View class="flex-row flex-wrap items-center gap-1.5">
        <Each of={STEWARD_PRESETS} key={(preset) => preset.id}>
          {(preset) => (
            <Button
              testID={`${props.testIDPrefix}-preset-${preset().id}`}
              label={preset().label()}
              variant="outline"
              wrap
              disabled={!props.online || busy()}
              onPress={() => void pickPreset(preset())}
            />
          )}
        </Each>
      </View>
      <If when={previewOpen()}>
        <View testID={`${props.testIDPrefix}-preview`} class="gap-2 rounded-(--radius-card) border border-line-1 bg-surface-1 p-2.5">
          <View class="flex-row flex-wrap items-center gap-1.5">
            <Each of={WATCH_CATEGORIES}>
              {(category) => {
                const active = () => selectedCategories().has(category());
                return (
                  <Button
                    testID={`${props.testIDPrefix}-cat-${category()}`}
                    label={watchCategoryLabels[category()]()}
                    icon={active() ? "check" : undefined}
                    variant={active() ? "solid" : "outline"}
                    selected={active()}
                    disabled={!props.online || busy()}
                    onPress={() => selectedCategories.update((current) => toggled(current, category(), !active()))}
                  />
                );
              }}
            </Each>
          </View>
          <View class="flex-row flex-wrap items-center justify-between gap-2">
            <View class="flex-row flex-wrap items-center gap-1.5">
              <View testID={`${props.testIDPrefix}-schedule`} class="rounded-full bg-surface-2 px-2.5 py-0.5">
                <Txt size="small" tone="2">{reportScheduleSummary(selectedSchedule())}</Txt>
              </View>
              <If when={selectedAutoApprove().length > 0}>
                <View testID={`${props.testIDPrefix}-auto-approve`} class="rounded-full bg-surface-2 px-2.5 py-0.5">
                  <Txt size="small" tone="2">{tn("steward.setup.autoApproveCount", selectedAutoApprove().length)}</Txt>
                </View>
              </If>
              <If when={parserMode()}>
                {(mode) => (
                  <Txt testID={`${props.testIDPrefix}-parser-mode`} size="small" tone="3">
                    {parserModeLabels[mode()]()}
                  </Txt>
                )}
              </If>
            </View>
            <Button
              testID={`${props.testIDPrefix}-apply`}
              label={props.applyLabel}
              variant="solid"
              busy={apply.busy()}
              disabled={!props.online || busy()}
              onPress={() => void apply()}
            />
          </View>
        </View>
      </If>
    </View>
  );
}
