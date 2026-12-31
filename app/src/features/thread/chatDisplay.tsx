import { subagentActive } from "./describe";
import { heldRow, type Display } from "./display";
import { drawPart, unfoldStep } from "./parts";
import { createRowProjector, queuedRows, speaker, type Row } from "./rows";
import { MediaStep, ThinkingStep, WorkedStep, WorkingStep } from "./Steps";

export const chatDisplay: Display<Row> = {
  projector() {
    const project = createRowProjector();
    return (input) => project({ ...input, delegationActive: subagentActive });
  },
  queued: queuedRows,
  speaker,
  unfold(rows, itemId, open) {
    const turn = rows().find((row) => row.kind === "worked" && row.itemIds.includes(itemId));
    if (turn) open(turn.key);
    unfoldStep(rows, itemId, open);
  },
  draw(kind, row, place) {
    const as = heldRow<Row>(kind, row);
    switch (kind) {
      case "worked":
        return <WorkedStep rowKey={as<"worked">().key} itemIds={as<"worked">().itemIds} durationMs={as<"worked">().durationMs} stopped={as<"worked">().stopped} open={as<"worked">().open} />;
      case "renderGap":
        return null;
      case "media":
        return <MediaStep rowKey={as<"media">().key} itemIds={as<"media">().itemIds} />;
      case "working":
        return <WorkingStep startedAt={as<"working">().startedAt} />;
      case "thinking":
        return <ThinkingStep compacting={false} />;
      default:
        return drawPart(kind, row, place);
    }
  },
};
