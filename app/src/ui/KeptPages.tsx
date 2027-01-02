import { computed, context, untracked, View, type Accessor, type JSX } from "nsh";

export const PageShown = context<Accessor<boolean>>(() => true);

export function KeptPage(props: { shown: boolean; children: JSX.Element }) {
  const around = PageShown();
  return (
    <View class="absolute inset-0" classList={{ invisible: !props.shown }} disabled={!props.shown} accessibilityElementsHidden={!props.shown}>
      <PageShown.Provider value={() => around() && props.shown}>{props.children}</PageShown.Provider>
    </View>
  );
}

export function KeptPages<V extends string>(props: { value: V; children: (value: V) => JSX.Element }) {
  const opened = computed<readonly V[]>((before: readonly V[] | undefined) =>
    before?.includes(props.value) ? before : [...(before ?? []), props.value]);
  return (
    <View class="relative min-h-0 min-w-0 flex-1">
      <Each of={opened()} key={(value) => value}>
        {(value) => {
          const own = untracked(value);
          return <KeptPage shown={props.value === own}>{props.children(own)}</KeptPage>;
        }}
      </Each>
    </View>
  );
}
