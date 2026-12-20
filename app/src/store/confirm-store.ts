// Rückfragen vor Folgen (Entfernen …). Angezeigt von ConfirmHost im AppShell.
import { create } from "zustand";

export interface ConfirmOptions {
  title: string;
  description: string;
  confirmLabel: string;
  tone?: "danger" | "default";
}

interface ConfirmState {
  pending: ConfirmOptions | null;
  /** Fragt nach und liefert die Antwort. Eine neue Frage beantwortet die alte mit „nein“. */
  ask: (options: ConfirmOptions) => Promise<boolean>;
  answer: (confirmed: boolean) => void;
}

export const useConfirmStore = create<ConfirmState>()((set) => {
  let resolve: ((confirmed: boolean) => void) | null = null;
  return {
    pending: null,
    ask: (options) => {
      resolve?.(false);
      set({ pending: options });
      return new Promise<boolean>((done) => {
        resolve = done;
      });
    },
    answer: (confirmed) => {
      resolve?.(confirmed);
      resolve = null;
      set({ pending: null });
    },
  };
});

export function useConfirm() {
  return useConfirmStore((s) => s.ask);
}
