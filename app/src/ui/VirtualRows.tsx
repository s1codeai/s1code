import { List, type JSX } from "nsh";
import { scrollbarTheme } from "./scrollbar";

const indexKey = (_item: unknown, index: number) => String(index);

export function VirtualRows<T>(props: {
  each: T[];
  keyExtractor: "index" | ((item: T) => string);
  estimatedItemSize: number;
  contentClass?: string;
  initialScrollIndex?: number;
  children: (item: () => T) => JSX.Element;
}) {
  const key = props.keyExtractor;
  return (
    <List scrollbar={scrollbarTheme} viewport="parent" class="w-full" each={props.each} keyExtractor={key === "index" ? indexKey : key}
      estimatedItemSize={props.estimatedItemSize} initialScrollIndex={props.initialScrollIndex} contentClass={props.contentClass}>
      {(row) => key === "index" ? props.children(row) : (
        <Each of={[row()]} key={key}>
          {(item) => props.children(item)}
        </Each>
      )}
    </List>
  );
}
