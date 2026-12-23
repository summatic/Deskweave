import { createRoot } from "react-dom/client";
import { App } from "./app.tsx";
import { startTheme } from "./theme.ts";

if (navigator.platform.startsWith("Mac")) document.documentElement.dataset.platform = "mac";
startTheme();
createRoot(document.getElementById("app")!).render(<App />);
