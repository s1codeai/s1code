import { computed, Shader, shadersAvailable, signal, token, untracked, View, type AnimatedNode } from "nsh";
import { watch } from "../lib/reactive";
import { materialShader, MATERIALS, type MaterialName } from "./materialShader";
import { animatedValue, crossfade, motionEnabled } from "./motion";

const materials: Record<string, MaterialName> = {
  claude: "ember",
  codex: "stars",
  agy: "aurora",
  gemini: "aurora",
  dsh: "abyss",
  pi: "blocks",
  opencode: "matrix",
};

const accents: Record<MaterialName, () => string> = {
  steel: () => token("material-steel"),
  ember: () => token("material-ember"),
  stars: () => token("material-stars"),
  aurora: () => token("material-aurora"),
  abyss: () => token("material-abyss"),
  blocks: () => token("material-blocks"),
  matrix: () => token("material-matrix"),
};

const materialOf = (kind: string | undefined): MaterialName => materials[kind ?? ""] ?? "steel";

export const materialAccent = (kind: string | undefined): string => accents[materialOf(kind)]();

export const materialShade = () => ({ filter: `drop-shadow(0 1px 3px ${token("material-shade")})` });

export type MaterialProps = {
  kind?: string;
  energy: number;
  speed?: number;
  fill?: AnimatedNode;
  ghost?: number;
  solid?: number;
  slim?: boolean;
  class?: string;
  testID?: string;
};

const origin = 12;

export function Material(props: MaterialProps) {
  const drawn = signal(false);
  const index = () => MATERIALS.indexOf(materialOf(props.kind));
  const fade = crossfade(index);
  const energy = animatedValue(() => props.energy);
  const ghost = animatedValue(() => props.ghost ?? 0);
  const solid = animatedValue(() => props.solid ?? 1);
  const thick = animatedValue(() => props.slim ? 8 : 24);
  const rate = computed(() => (0.55 + 1.15 * props.energy) * (props.speed ?? 1));
  const born = performance.now();
  const clock = signal({ phase: origin, rate: untracked(rate) });
  watch(rate, (next) => {
    const now = untracked(clock);
    const elapsed = (performance.now() - born) / 1000;
    if (next !== now.rate) clock.set({ phase: now.phase + (now.rate - next) * elapsed, rate: next });
  });
  return (
    <View testID={props.testID} class={`pointer-events-none overflow-hidden ${props.class ?? ""}`} accessibilityElementsHidden>
      <If when={!drawn() || !shadersAvailable()}>
        <View class="absolute inset-0 overflow-hidden" classList={{ "inset-y-2 rounded-full": props.slim }}>
          <View class="absolute inset-0" style={{ backgroundColor: materialAccent(props.kind), opacity: props.fill ? Math.max(props.ghost ?? 0, 0.2) : 0.7 }} />
          <If when={props.fill}>
            {(fill) => <View class="absolute inset-y-0 right-full w-full" style={{ backgroundColor: materialAccent(props.kind), opacity: props.solid ?? 1, transform: [{ translateX: fill() }] }} />}
          </If>
        </View>
      </If>
      <If when={shadersAvailable()}>
        <Shader
          class="absolute inset-0"
          source={materialShader}
          paused={!motionEnabled()}
          onReady={() => drawn.set(true)}
          uniforms={{
            material: index(),
            previous: fade.previous(),
            blend: fade.progress,
            energy,
            phase: clock().phase,
            rate: clock().rate,
            zoom: 1,
            fill: props.fill ?? -1,
            ghost,
            solid,
            thick: props.fill ? thick : 0,
            track: props.fill ? token("surface-3") : "transparent",
          }}
        />
      </If>
    </View>
  );
}
