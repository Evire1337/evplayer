import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { defaultYear } from "./recap";

// Whether «Итоги года» are on the screen, and which screen of them: the window lets go of its
// pages while it is hidden (App.tsx), and coming back should not start the stories over.

interface RecapState {
  open: boolean;
  year: number;
  index: number;
  /** the year whose card on Home was closed: it comes back with the next year's recap */
  hidden: number | null;
  /** the stories without their music (the button in their corner) */
  silent: boolean;
}

export const useRecap = create<RecapState>()(
  persist((): RecapState => ({ open: false, year: defaultYear(), index: 0, hidden: null, silent: false }), {
    name: "evplayer.recap.v1",
    storage: createJSONStorage(() => localStorage),
    partialize: (s) => ({ hidden: s.hidden, silent: s.silent }) as RecapState,
  }),
);

export const openRecap = (year = defaultYear()) => useRecap.setState({ open: true, year, index: 0 });
export const closeRecap = () => useRecap.setState({ open: false });
export const hideRecapCard = (year: number) => useRecap.setState({ hidden: year });
