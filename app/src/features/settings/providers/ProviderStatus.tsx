import { View } from "nsh";
import type { AgentView } from "../../../store/types";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Txt } from "../../../ui/Txt";
import { providerChecking, providerSummary, statusGlyph } from "./status";

export function ProviderStatus(props: { agent: AgentView; detail?: boolean }) {
  const glyph = (): GlyphKind => {
    const health = props.agent.health;
    if (providerChecking(props.agent)) return "spin";
    if (health?.message === "signInUnchecked") return "idle";
    if (health?.state === "warning") return "warning";
    if (health?.state === "error") return "destructive";
    return statusGlyph(props.agent);
  };
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Glyph kind={glyph()} />
      <Txt size="small" tone="3" shrink lines={props.detail ? undefined : 1}>
        {providerSummary(props.agent, !!props.detail)}
      </Txt>
    </View>
  );
}
