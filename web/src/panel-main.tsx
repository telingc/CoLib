import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { BountyDrafts } from "./components/BountyForm";
import { PanelApp } from "./PanelApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <BountyDrafts>
      <PanelApp />
    </BountyDrafts>
  </StrictMode>,
);
