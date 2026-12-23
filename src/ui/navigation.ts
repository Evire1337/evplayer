import { create } from "zustand";

export type Page = "now" | "home" | "search" | "library" | "playlist" | "files" | "studio" | "settings" | "artist" | "smart" | "collection";

interface NavState {
  page: Page;
  /** for "playlist": a playlist id or "likes"; "artist": an artist id; "smart": the kind */
  playlistId?: string;
  /** artist name, shown while the artist page loads */
  label?: string;
  back: Array<{ page: Page; playlistId?: string; label?: string }>;
  go: (page: Page, playlistId?: string, label?: string) => void;
  goBack: () => void;
}

export const useNavigation = create<NavState>((set) => ({
  page: "home",
  back: [],
  go: (page, playlistId, label) =>
    set((s) =>
      s.page === page && s.playlistId === playlistId
        ? s
        : { page, playlistId, label, back: [...s.back, { page: s.page, playlistId: s.playlistId, label: s.label }].slice(-30) },
    ),
  goBack: () =>
    set((s) => {
      const prev = s.back[s.back.length - 1];
      return prev ? { ...prev, back: s.back.slice(0, -1) } : s;
    }),
}));

/** what is open over the pages, the newest last */
const overlays: Array<() => void> = [];

/** the phone's "back" closes this before it goes to the previous tab; returns the way to take it off */
export function closeOnBack(close: () => void): () => void {
  overlays.push(close);
  return () => {
    const at = overlays.indexOf(close);
    if (at >= 0) overlays.splice(at, 1);
  };
}

// the phone's "back" gesture: what is open over the page, then the previous tab; on the first tab the app goes to the
// background (MainActivity.kt), so the music keeps playing
if (typeof window !== "undefined") {
  window.__evplayerBack = () => {
    const close = overlays.at(-1);
    if (close) {
      close();
      return true;
    }
    const { back, goBack } = useNavigation.getState();
    if (!back.length) return false;
    goBack();
    return true;
  };
}
