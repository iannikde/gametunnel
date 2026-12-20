import type { ReactNode } from "react";

import { cx } from "./cx";

export type Tone = "success" | "warning" | "danger" | "muted";

const dot: Record<Tone, string> = {
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger",
  muted: "bg-border-control",
};

const text: Record<Tone, string> = {
  success: "text-success",
  warning: "text-warning",
  danger: "text-danger",
  muted: "text-muted",
};

/** Zustand mit Punkt und Wort. Farbe allein reicht nie. */
export function StatusText({ tone, children }: { tone: Tone; children: ReactNode }) {
  return (
    <span className={cx("inline-flex items-center gap-1.5 text-sm", text[tone])}>
      <span className={cx("size-2 shrink-0 rounded-full", dot[tone])} aria-hidden />
      {children}
    </span>
  );
}

/** Nur der Punkt, z. B. am Zeilenanfang. Die Bedeutung steht daneben als Text. */
export function StatusDot({ tone }: { tone: Tone }) {
  return <span className={cx("size-2.5 shrink-0 rounded-full", dot[tone])} aria-hidden />;
}
