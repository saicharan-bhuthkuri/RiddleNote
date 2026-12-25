import {
  loadPluginSettings,
  registerPluginSettings,
  savePluginSettings,
} from "$lib/settings/pluginSettings";

export interface TypstPluginSettings {
  liveSplitPreview: boolean;
  autoFetchPackages: boolean;
}

export const TYPST_PLUGIN_ID = "typst";

export const DEFAULT_TYPST_SETTINGS: TypstPluginSettings = {
  liveSplitPreview: true,
  autoFetchPackages: true,
};

let registered = false;

export function ensureTypstPluginRegistered(): void {
  if (registered) return;
  registered = true;
  registerPluginSettings({
    id: TYPST_PLUGIN_ID,
    name: "Typst",
    description:
      "Headless Typst compiler, @preview/@local package support, buffered SVG preview, and PDF/SVG export.",
    searchItems: [
      { label: "Typst live split preview", keywords: "typst preview split svg" },
      { label: "Typst auto-fetch @preview packages", keywords: "typst packages universe plugin" },
    ],
  });
}

function detectDeviceProfile(): "desktop" | "mobile" | "tablet" {
  if (typeof window === "undefined") return "desktop";
  const w = window.innerWidth;
  if (w > 0 && w <= 768) return "mobile";
  if (w > 768 && w <= 1024) return "tablet";
  return "desktop";
}

export async function getTypstPluginSettings(
  vaultPath: string,
  device: "desktop" | "mobile" | "tablet" = detectDeviceProfile()
): Promise<TypstPluginSettings> {
  if (!vaultPath) return { ...DEFAULT_TYPST_SETTINGS };
  try {
    const raw = await loadPluginSettings(vaultPath, TYPST_PLUGIN_ID, device);
    return {
      liveSplitPreview:
        typeof raw.liveSplitPreview === "boolean"
          ? raw.liveSplitPreview
          : DEFAULT_TYPST_SETTINGS.liveSplitPreview,
      autoFetchPackages:
        typeof raw.autoFetchPackages === "boolean"
          ? raw.autoFetchPackages
          : DEFAULT_TYPST_SETTINGS.autoFetchPackages,
    };
  } catch {
    return { ...DEFAULT_TYPST_SETTINGS };
  }
}

export async function setTypstLiveSplitPreview(
  vaultPath: string,
  enabled: boolean,
  device: "desktop" | "mobile" | "tablet" = detectDeviceProfile()
): Promise<void> {
  if (!vaultPath) return;
  await savePluginSettings(vaultPath, TYPST_PLUGIN_ID, device, {
    liveSplitPreview: enabled,
  });
  window.dispatchEvent(
    new CustomEvent("rn-typst-split-changed", { detail: { vaultPath, enabled } })
  );
}
