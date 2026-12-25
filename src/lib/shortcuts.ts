import { useEffect, useRef } from "react";

const isMac = /Mac/i.test(navigator.userAgent);
const mod = isMac ? "⌘" : "Ctrl+";

/** Shown in Settings. Keep in step with the keys below. */
export const shortcutList = [
  { keys: `${mod}O`, does: "Add a folder" },
  { keys: `${mod}1 to ${mod}6`, does: "Home, Images, Videos, Reports, History, Settings" },
  { keys: "F5", does: "Look through the folder on Home again" },
];

interface Actions {
  addFolder: () => void;
  /** 0 for the first item in the sidebar. */
  section: (index: number) => void;
  rescan: () => void;
}

/**
 * App-wide keys. F5 and Ctrl+R would otherwise reload the page, and with it lose
 * the plan on screen. Nothing here changes files.
 */
export function useShortcuts(actions: Actions) {
  const latest = useRef(actions);
  latest.current = actions;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const withMod = (isMac ? e.metaKey : e.ctrlKey) && !e.altKey && !e.shiftKey;
      const key = e.key.toLowerCase();
      // Ctrl+Shift+R reloads as well.
      if (key === "f5" || (key === "r" && (e.ctrlKey || e.metaKey))) latest.current.rescan();
      else if (withMod && key === "o") latest.current.addFolder();
      else if (withMod && key >= "1" && key <= "7") latest.current.section(Number(key) - 1);
      else return;
      e.preventDefault();
    };
    // The browser menu offers Reload and Print. Keep it only where it can copy or paste.
    const onMenu = (e: MouseEvent) => {
      const editable = (e.target as HTMLElement).closest("input, textarea");
      if (!editable && !window.getSelection()?.toString()) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("contextmenu", onMenu);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("contextmenu", onMenu);
    };
  }, []);
}
