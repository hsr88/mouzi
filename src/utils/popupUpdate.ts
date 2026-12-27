import type { Update } from "@tauri-apps/plugin-updater";

const lastCurrent = "mouzi.updater.lastCurrent";
const hour = 60 * 60 * 1000;

// A recreated popup has no React state. Only remember a successful "up to date"
// response, never the updater's webview-bound handle or a failed request.
export async function checkPopupUpdate(
  check: () => Promise<Update | null>,
  host: Pick<Window, "localStorage"> = window,
) {
  try {
    const age = Date.now() - Number(host.localStorage.getItem(lastCurrent));
    if (age >= 0 && age < hour) return null;
  } catch {
    // Storage is optional. Still allow the updater to run.
  }

  const update = await check();
  if (!update) {
    try {
      host.localStorage.setItem(lastCurrent, String(Date.now()));
    } catch {
      // Some profiles disallow persistent storage.
    }
  }
  return update;
}
