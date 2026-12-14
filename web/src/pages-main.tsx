import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { PagesApp } from "./PagesApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PagesApp />
  </StrictMode>,
);
