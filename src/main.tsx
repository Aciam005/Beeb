import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";

import "@fontsource/space-grotesk/600.css";
import "@fontsource/space-grotesk/700.css";
import "@fontsource/lato/400.css";
import "@fontsource/lato/600.css";
import "@fontsource/lato/700.css";
import "@fontsource/space-mono/400.css";
import "material-symbols/outlined.css";
import "./styles/apiary.css";

import { AppShell } from "./components/AppShell";
import { useBeebStore } from "./store/useBeebStore";

function Root() {
  useEffect(() => {
    void useBeebStore.getState().initialize();
  }, []);

  return <AppShell />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
