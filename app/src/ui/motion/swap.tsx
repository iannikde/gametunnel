import { AnimatePresence, motion as m } from "motion/react";
import type { ReactNode } from "react";

import { motion } from "../../tokens/motion";

/** Tauscht Inhalt mit kurzer Überblendung, sobald sich `swapKey` ändert. */
export function Swap({ swapKey, children }: { swapKey: string; children: ReactNode }) {
  return (
    <AnimatePresence mode="wait" initial={false}>
      <m.span
        key={swapKey}
        className="inline-flex items-center gap-2"
        initial={{ opacity: 0, scale: 0.85 }}
        animate={{ opacity: 1, scale: 1 }}
        exit={{ opacity: 0, scale: 0.85 }}
        transition={{ duration: motion.duration.fast, ease: motion.ease }}
      >
        {children}
      </m.span>
    </AnimatePresence>
  );
}
