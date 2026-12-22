import * as RadixAlert from "@radix-ui/react-alert-dialog";
import { AnimatePresence, motion as m } from "motion/react";

import { motion } from "../../tokens/motion";
import { Button } from "../button";

interface AlertDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel: string;
  cancelLabel?: string;
  tone?: "danger" | "default";
  onAnswer: (confirmed: boolean) => void;
}

const fade = { duration: motion.duration.normal, ease: motion.ease };

/** Rückfrage vor einer Handlung mit Folgen. */
export function AlertDialog({
  open,
  title,
  description,
  confirmLabel,
  cancelLabel = "Abbrechen",
  tone = "default",
  onAnswer,
}: AlertDialogProps) {
  return (
    <RadixAlert.Root open={open} onOpenChange={(next) => !next && onAnswer(false)}>
      <AnimatePresence>
        {open && (
          <RadixAlert.Portal forceMount>
            <RadixAlert.Overlay asChild forceMount>
              <m.div
                className="fixed inset-0 bg-overlay"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={fade}
              />
            </RadixAlert.Overlay>
            <div className="pointer-events-none fixed inset-0 flex items-center justify-center p-4">
              <RadixAlert.Content asChild forceMount>
                <m.div
                  className="pointer-events-auto flex max-h-full w-full max-w-[360px] flex-col gap-4 overflow-y-auto overscroll-contain rounded-lg bg-surface p-5 wrap-anywhere shadow-float"
                  initial={{ opacity: 0, scale: 0.96 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.96 }}
                  transition={fade}
                >
                  <div className="flex flex-col gap-1">
                    <RadixAlert.Title className="text-xl font-semibold">{title}</RadixAlert.Title>
                    <RadixAlert.Description className="text-sm text-muted">{description}</RadixAlert.Description>
                  </div>
                  <div className="flex flex-wrap justify-end gap-2">
                    <RadixAlert.Cancel asChild>
                      <Button variant="secondary">{cancelLabel}</Button>
                    </RadixAlert.Cancel>
                    <RadixAlert.Action asChild>
                      <Button variant={tone === "danger" ? "danger" : "action"} onClick={() => onAnswer(true)}>
                        {confirmLabel}
                      </Button>
                    </RadixAlert.Action>
                  </div>
                </m.div>
              </RadixAlert.Content>
            </div>
          </RadixAlert.Portal>
        )}
      </AnimatePresence>
    </RadixAlert.Root>
  );
}
