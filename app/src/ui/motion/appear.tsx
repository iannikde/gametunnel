import { AnimatePresence, motion as m } from "motion/react";
import type { ReactNode } from "react";

import { motion } from "../../tokens/motion";

/** Blendet Inhalt weich ein und aus, je nach `show`. */
export function Appear({ show, children }: { show: boolean; children: ReactNode }) {
  return (
    <AnimatePresence initial={false}>
      {show && (
        <m.div
          initial={{ opacity: 0, y: -motion.offset }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -motion.offset }}
          transition={{ duration: motion.duration.normal, ease: motion.ease }}
        >
          {children}
        </m.div>
      )}
    </AnimatePresence>
  );
}
