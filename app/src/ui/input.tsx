import type { InputHTMLAttributes } from "react";

import { cx } from "./cx";

export function Input({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  const invalid = props["aria-invalid"] === true || props["aria-invalid"] === "true";
  return (
    <input
      className={cx(
        "h-11 w-full rounded-sm border bg-surface px-4 text-base text-foreground placeholder:text-muted",
        invalid ? "border-danger" : "border-border-control",
        className,
      )}
      {...props}
    />
  );
}
