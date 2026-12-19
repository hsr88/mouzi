export const PRIVATE_BETA = false;
export const MSIX_TEST = import.meta.env.VITE_MOUZI_MSIX_TEST === "1";
export const MSIX_STORE = MSIX_TEST || import.meta.env.VITE_MOUZI_MSIX_STORE === "1";
export const UPDATER_DISABLED = PRIVATE_BETA || MSIX_STORE;
export const MSIX_TEST_NOTICE = "MSIX test: separate settings; no folders watched by default. GitHub updates, autostart and Explorer integration are disabled in this test package.";
