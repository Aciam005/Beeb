import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "@fontsource/space-grotesk/600.css";
import "@fontsource/space-grotesk/700.css";
import "@fontsource/lato/400.css";
import "@fontsource/lato/600.css";
import "@fontsource/lato/700.css";
import "@fontsource/space-mono/400.css";
import "material-symbols/outlined.css";
import "./styles/apiary.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <main className="flex min-h-screen items-center justify-center bg-surface text-on-surface">
      <h1 className="rounded font-display text-display-lg">Beeb</h1>
    </main>
  </StrictMode>,
);
