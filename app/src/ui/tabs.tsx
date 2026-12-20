import type { KeyboardEvent } from "react";

import { cx } from "./cx";

export interface TabItem<T extends string> {
  value: T;
  label: string;
}

interface TabsProps<T extends string> {
  label: string;
  items: TabItem<T>[];
  value: T;
  onChange: (value: T) => void;
}

export const tabId = (value: string) => `reiter-${value}`;
export const panelId = (value: string) => `bereich-${value}`;

/** Umschalter zwischen Bereichen. Pfeiltasten wechseln den Reiter. */
export function Tabs<T extends string>({ label, items, value, onChange }: TabsProps<T>) {
  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = items[(index + step + items.length) % items.length];
    if (!next) return;
    onChange(next.value);
    const sibling = step > 0 ? event.currentTarget.nextElementSibling : event.currentTarget.previousElementSibling;
    const target =
      sibling ?? (step > 0 ? event.currentTarget.parentElement?.firstElementChild : event.currentTarget.parentElement?.lastElementChild);
    if (target instanceof HTMLElement) target.focus();
  }

  return (
    <div role="tablist" aria-label={label} className="flex rounded-full bg-surface-strong p-1">
      {items.map((item, index) => {
        const selected = item.value === value;
        return (
          <button
            key={item.value}
            type="button"
            role="tab"
            id={tabId(item.value)}
            aria-selected={selected}
            aria-controls={panelId(item.value)}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(item.value)}
            onKeyDown={(event) => onKeyDown(event, index)}
            className={cx(
              "h-11 flex-1 rounded-full text-sm font-medium transition-colors",
              selected ? "bg-surface text-foreground" : "text-muted hover:text-foreground",
            )}
          >
            {item.label}
          </button>
        );
      })}
    </div>
  );
}
