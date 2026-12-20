// Bewegungs-Tokens für Motion. Nur Transform und Opacity animieren.
export const motion = {
  duration: { fast: 0.12, normal: 0.2 },
  ease: [0.2, 0, 0, 1] as const,
  /** Kleiner Versatz beim Erscheinen. */
  offset: 6,
};
