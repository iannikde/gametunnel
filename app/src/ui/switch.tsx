import { cx } from "./cx";

interface SwitchProps {
  id?: string;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}

export function Switch({ id, checked, onCheckedChange, label, disabled }: SwitchProps) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onCheckedChange(!checked)}
      className="flex h-11 w-14 shrink-0 items-center justify-center rounded-full disabled:opacity-50"
    >
      <span
        className={cx(
          "flex h-7 w-12 items-center rounded-full p-0.5 transition-colors",
          checked ? "justify-end bg-success" : "justify-start bg-border-control",
        )}
      >
        <span className="size-6 rounded-full bg-surface" />
      </span>
    </button>
  );
}
