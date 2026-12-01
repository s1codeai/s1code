import { Image, type ImageAsset } from "nsh";
import claude from "../../assets/logos/claude.svg";
import gemini from "../../assets/logos/gemini.svg";
import openai from "../../assets/logos/openai.svg";
import { Icon } from "./Icon";

export type LogoSize = 12 | 14 | 16 | 18;

type Mark = { src: ImageAsset; tint: "claude" | "gemini" | "ink" };

const marks: Record<string, Mark> = {
  claude: { src: claude, tint: "claude" },
  codex: { src: openai, tint: "ink" },
  agy: { src: gemini, tint: "gemini" },
  gemini: { src: gemini, tint: "gemini" },
};

export function hasLogo(kind: string): boolean {
  return kind in marks;
}

export function AgentLogo(props: { kind: string; size?: LogoSize; testID?: string }) {
  const size = () => props.size ?? 16;
  const mark = () => marks[props.kind];
  return (
    <If when={mark()} else={<Icon name="cube" size={size()} tone="3" testID={props.testID} />}>
      {(found) => (
        <Image
          testID={props.testID}
          src={found().src}
          class="shrink-0"
          classList={{
            "size-3": size() === 12,
            "size-3.5": size() === 14,
            "size-4": size() === 16,
            "size-[18px]": size() === 18,
            "tint-brand-claude": found().tint === "claude",
            "tint-brand-gemini": found().tint === "gemini",
            "tint-fg-1": found().tint === "ink",
          }}
        />
      )}
    </If>
  );
}
