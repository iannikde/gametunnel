/** Zeichen der App: Tunnel mit Licht in der Mitte. */
export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden>
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="3" />
      <circle cx="12" cy="12" r="3" className="fill-success" />
    </svg>
  );
}
