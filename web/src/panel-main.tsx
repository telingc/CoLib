import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { BountyDrafts } from "./components/BountyForm";
import { PanelApp } from "./PanelApp";
import { UploadPage } from "./components/PdfUpload";
import { exchangePage } from "./lib/manualPdf";

const root = createRoot(document.getElementById("root")!);
if (window.parent === window && /\/upload\/?$/.test(location.pathname)) {
  document.documentElement.classList.toggle(
    "dark",
    matchMedia("(prefers-color-scheme: dark)").matches,
  );
  document.title = "CoLib · 上传 PDF";
  root.render(<UploadPage exchange={exchangePage()} />);
} else
  root.render(
    <StrictMode>
      <BountyDrafts>
        <PanelApp />
      </BountyDrafts>
    </StrictMode>,
  );
