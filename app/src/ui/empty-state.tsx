import type { ReactNode } from "react";

export function EmptyState({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 rounded-md border border-border px-4 py-5 text-center">
      <p className="text-base font-medium">{title}</p>
      <p className="text-sm text-muted">{children}</p>
    </div>
  );
}
