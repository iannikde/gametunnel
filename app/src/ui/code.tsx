import type { ReactNode } from "react";

import { cx } from "./cx";

/** Feste Breite für Adressen und IDs, markierbar. */
export function Code({ children, className }: { children: ReactNode; className?: string }) {
  return <span className={cx("font-mono text-sm tabular-nums select-text", className)}>{children}</span>;
}
