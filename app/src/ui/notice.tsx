import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./icon";
import type { Tone } from "./status-text";

interface NoticeProps {
  tone?: Tone;
  icon: LucideIcon;
  children: ReactNode;
  action?: ReactNode;
}

const iconColor: Record<Tone, string> = {
  success: "text-success",
  warning: "text-warning",
  danger: "text-danger",
  muted: "text-muted",
};

/** Hinweis auf getönter Fläche, optional mit einer Aktion rechts. */
export function Notice({ tone = "muted", icon, children, action }: NoticeProps) {
  return (
    <div role={tone === "danger" ? "alert" : "status"} className="flex items-center gap-3 rounded-md bg-surface-muted px-4 py-2.5 text-sm">
      <Icon icon={icon} className={cx("shrink-0", iconColor[tone])} />
      <div className="min-w-0 flex-1">{children}</div>
      {action}
    </div>
  );
}
