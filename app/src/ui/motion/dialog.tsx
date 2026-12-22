import * as RadixDialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { AnimatePresence, motion as m } from "motion/react";
import type { ReactElement, ReactNode } from "react";

import { motion } from "../../tokens/motion";
import { Button } from "../button";
import { Icon } from "../icon";

interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  trigger?: ReactElement;
  title: string;
  description?: ReactNode;
  children: ReactNode;
}

const fade = { duration: motion.duration.normal, ease: motion.ease };

/** Info oder Formular über dem Fenster. Für Rückfragen AlertDialog nehmen. */
export function Dialog({ open, onOpenChange, trigger, title, description, children }: DialogProps) {
  return (
    <RadixDialog.Root open={open} onOpenChange={onOpenChange}>
      {trigger && <RadixDialog.Trigger asChild>{trigger}</RadixDialog.Trigger>}
      <AnimatePresence>
        {open && (
          <RadixDialog.Portal forceMount>
            <RadixDialog.Overlay asChild forceMount>
              <m.div
                className="fixed inset-0 bg-overlay"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={fade}
              />
            </RadixDialog.Overlay>
            <div className="pointer-events-none fixed inset-0 flex items-center justify-center p-4">
              <RadixDialog.Content asChild forceMount {...(description ? {} : { "aria-describedby": undefined })}>
                <m.div
                  className="pointer-events-auto flex max-h-full w-full max-w-[400px] flex-col gap-4 overflow-y-auto overscroll-contain rounded-lg bg-surface p-5 wrap-anywhere shadow-float"
                  initial={{ opacity: 0, y: motion.offset * 2 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: motion.offset * 2 }}
                  transition={fade}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="flex min-w-0 flex-col gap-1 pt-2">
                      <RadixDialog.Title className="text-xl font-semibold">{title}</RadixDialog.Title>
                      {description && <RadixDialog.Description className="text-sm text-muted">{description}</RadixDialog.Description>}
                    </div>
                    <RadixDialog.Close asChild>
                      <Button variant="ghost" size="icon" aria-label="Schließen" autoFocus>
                        <Icon icon={X} />
                      </Button>
                    </RadixDialog.Close>
                  </div>
                  {children}
                </m.div>
              </RadixDialog.Content>
            </div>
          </RadixDialog.Portal>
        )}
      </AnimatePresence>
    </RadixDialog.Root>
  );
}

/** Knopf, der den Dialog schließt („Abbrechen“). */
export function DialogClose({ children }: { children: ReactNode }) {
  return (
    <RadixDialog.Close asChild>
      <Button variant="secondary">{children}</Button>
    </RadixDialog.Close>
  );
}

/** Knopfleiste am Ende eines Dialogs, Hauptaktion rechts. */
export function DialogActions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap justify-end gap-2 pt-1">{children}</div>;
}
