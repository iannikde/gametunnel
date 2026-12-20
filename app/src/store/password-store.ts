// Nur die ID des sichtbaren Feldes speichern. Das Passwort bleibt in der Eingabe.
import { create } from "zustand";

interface PasswordState {
  visibleId: string | null;
  toggle: (id: string) => void;
  hide: (id: string) => void;
}

export const usePasswordStore = create<PasswordState>()((set) => ({
  visibleId: null,
  toggle: (id) => set((s) => ({ visibleId: s.visibleId === id ? null : id })),
  hide: (id) => set((s) => (s.visibleId === id ? { visibleId: null } : s)),
}));
