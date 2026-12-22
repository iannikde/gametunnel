import { Children, Fragment, type MouseEventHandler, type ReactNode } from "react";

import { cx } from "./cx";

interface ItemGroupProps {
  label?: string;
  children: ReactNode;
}

/** Liste von Zeilen auf einer Fläche. Die Trennlinien setzt die Gruppe. */
export function ItemGroup({ label, children }: ItemGroupProps) {
  const rows = Children.toArray(children);
  return (
    <div role="list" aria-label={label} className="flex flex-col rounded-md border border-border bg-surface">
      {rows.map((row, index) => (
        <Fragment key={index}>
          {index > 0 && <div className="mx-4 h-px bg-border" aria-hidden />}
          {row}
        </Fragment>
      ))}
    </div>
  );
}

interface ItemProps {
  leading?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  trailing?: ReactNode;
  /** Zusätzlicher Inhalt unter der Zeile (Hinweise, Formulare). */
  children?: ReactNode;
}

function ItemRow({ leading, title, description, trailing }: Omit<ItemProps, "children">) {
  return (
    <div className="flex min-h-11 items-center gap-3">
      {leading}
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-base font-medium">{title}</span>
        {description && <span className="truncate text-sm text-muted">{description}</span>}
      </div>
      {trailing && <div className="flex shrink-0 items-center gap-1">{trailing}</div>}
    </div>
  );
}

export function Item({ children, onContextMenu, ...row }: ItemProps & { onContextMenu?: MouseEventHandler<HTMLDivElement> }) {
  return (
    <div role="listitem" className="flex flex-col gap-2 px-4 py-2.5" onContextMenu={onContextMenu}>
      <ItemRow {...row} />
      {children}
    </div>
  );
}

interface PressableItemProps extends Omit<ItemProps, "children" | "trailing"> {
  onPress: () => void;
  disabled?: boolean;
  trailing?: ReactNode;
}

/** Ganze Zeile als Knopf, z. B. zum Auswählen. */
export function PressableItem({ onPress, disabled, ...row }: PressableItemProps) {
  return (
    <div role="listitem" className="flex">
      <button
        type="button"
        onClick={onPress}
        disabled={disabled}
        className={cx("min-w-0 flex-1 rounded-md px-4 py-2.5 text-left transition-colors hover:bg-surface-muted", disabled && "opacity-50")}
      >
        <ItemRow {...row} />
      </button>
    </div>
  );
}
