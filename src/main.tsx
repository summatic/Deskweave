import { createRoot } from "react-dom/client";
import { App } from "./app.tsx";
import { refuseStrayFiles } from "./secretary/files.tsx";
import { startTheme } from "./theme.ts";
import { startUiSettings } from "./ui-settings.ts";

if (navigator.platform.startsWith("Mac")) document.documentElement.dataset.platform = "mac";
startTheme();
startUiSettings();
refuseStrayFiles();
createRoot(document.getElementById("app")!).render(<App />);
