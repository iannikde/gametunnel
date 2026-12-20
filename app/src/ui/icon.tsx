import type { LucideIcon } from "lucide-react";

interface IconProps {
  icon: LucideIcon;
  size?: number;
  /** Nur setzen, wenn das Symbol allein steht und etwas bedeutet. */
  label?: string;
  className?: string;
}

export function Icon({ icon: Glyph, size = 18, label, className }: IconProps) {
  return <Glyph size={size} strokeWidth={2} aria-hidden={label ? undefined : true} aria-label={label} className={className} />;
}
