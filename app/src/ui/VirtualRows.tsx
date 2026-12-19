import { List, type JSX, type ListRef } from "nsh";

const indexKey = (_item: unknown, index: number) => String(index);

export function VirtualRows<T>(props: {
  each: T[];
  keyExtractor: "index" | ((item: T) => string);
  estimatedItemSize: number;
  contentClass?: string;
  gap?: number;
  initialScrollIndex?: number;
  listRef?: (list: ListRef) => void;
  children: (item: () => T) => JSX.Element;
}) {
  const key = props.keyExtractor;
  return (
    <List ref={props.listRef} viewport="parent" class="w-full" each={props.each} keyExtractor={key === "index" ? indexKey : key}
      estimatedItemSize={props.estimatedItemSize} initialScrollIndex={props.initialScrollIndex} contentClass={props.contentClass}
      contentStyle={props.gap === undefined ? undefined : { gap: props.gap }}>
      {(row) => key === "index" ? props.children(row) : (
        <Each of={[row()]} key={key}>
          {(item) => props.children(item)}
        </Each>
      )}
    </List>
  );
}
