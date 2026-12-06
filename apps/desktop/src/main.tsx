import React from "react";
import ReactDOM from "react-dom/client";
import "./monaco";
// Bundled with the app (OFL-1.1), so every PC gets the same font with no network.
import "@fontsource-variable/jetbrains-mono/wght.css";
import "./styles.css";
import App from "./App";
import { applyThemeNow } from "./state/prefs";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

applyThemeNow();

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });

// In a plain browser during `pnpm dev` there is no Tauri runtime; install a fake engine.
// `import.meta.env.DEV` is false in builds, so Vite drops the mock from the bundle.
const ready = import.meta.env.DEV && !("__TAURI_INTERNALS__" in window) ? import("./dev/mockIpc") : Promise.resolve();

ready.then(() =>
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </React.StrictMode>,
  ),
);
