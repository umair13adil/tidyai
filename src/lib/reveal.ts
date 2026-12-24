import { revealItemInDir } from "@tauri-apps/plugin-opener";

/** What the system calls its file manager. */
export const showLabel = /Windows/i.test(navigator.userAgent) ? "Show in File Explorer" : /Mac/i.test(navigator.userAgent) ? "Show in Finder" : "Show in folder";

/** Opens the folder of these files with the files selected. */
export async function showFiles(paths: string[]): Promise<void> {
  try {
    await revealItemInDir(paths);
  } catch (err) {
    console.warn(err);
    throw new Error(paths.length === 1 ? "The folder couldn’t be opened. The file may have been moved or deleted." : "The folder couldn’t be opened.");
  }
}
