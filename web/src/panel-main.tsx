import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { followSystemTheme } from "./lib/pageTheme";
import { BountyDrafts } from "./components/BountyForm";
import { PanelApp } from "./PanelApp";
import { UploadPage } from "./components/PdfUpload";
import { exchangePage } from "./lib/manualPdf";

const root = createRoot(document.getElementById("root")!);
if (window.parent === window && /\/upload\/?$/.test(location.pathname)) {
  followSystemTheme();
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
