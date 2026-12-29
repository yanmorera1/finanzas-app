import "@fontsource-variable/archivo/wdth.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Panel } from "./tray/Panel";
import "./styles.css";
import { ErrorBoundary } from "./ui/ErrorBoundary";

const panel = location.search === "?panel";
document.documentElement.classList.toggle("in-panel", panel);
// En macOS el contenido llega hasta los botones de la ventana.
document.documentElement.classList.toggle("mac", navigator.platform.startsWith("Mac"));
// Como en las demás apps, la ventana que no está al frente se ve apagada.
const front = () => document.documentElement.classList.toggle("away", !document.hasFocus());
addEventListener("focus", front);
addEventListener("blur", front);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>{panel ? <Panel /> : <App />}</ErrorBoundary>
  </StrictMode>,
);
