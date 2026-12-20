import { readFileSync, writeFileSync } from "node:fs";
import path from "path";
import { gzipSync } from "node:zlib";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, type Plugin } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

// Installed Windows launchers (including v0.6.9) parse client.json before
// they can replace themselves. The entire JSON must fit 2,097,152 UTF-16
// code units. Keep the offline PDF reader self-contained on all platforms.
// Only the build's static module enters the stream, never the draft or PDF.
function compactReview(): Plugin {
  return {
    name: "colib:compact-review",
    enforce: "post",
    generateBundle(_options, assets) {
      const scripts = Object.values(assets).filter((asset) => asset.type === "chunk");
      if (scripts.length !== 1 || !scripts[0].isEntry) {
        this.error("Expected a single inline review module");
      }
      const module = scripts[0];
      // The dashboard and the local handwriting reader share React, Markdown
      // and PDF.js. Ship the exact static module once, with two isolated shells.
      // Only the blank, signed template is used to reassemble the MCP resource.
      const html = readFileSync("dist/panel.html", "utf8");
      const tag = /<script type="module"[^>]*>/.exec(html);
      const end = html.lastIndexOf("</script>");
      if (!tag || end <= tag.index || html.includes("<!--COLIB_MODULE-->"))
        this.error("Rebuild the single-file dashboard before the reader");
      const start = tag.index + tag[0].length;
      const shell = html.slice(0, start) + "<!--COLIB_MODULE-->" + html.slice(end);
      writeFileSync("dist/workbench.gz.b64", gzipSync(shell, { level: 9 }).toString("base64"));
      const packed = gzipSync(html.slice(start, end), { level: 9 }).toString("base64");
      module.code = `(async () => {
        try {
          const data = atob("${packed}");
          const bytes = new Uint8Array(data.length);
          for (let i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
          const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
          const entry = document.createElement("script");
          entry.type = "module";
          entry.textContent = await new Response(stream).text();
          document.head.appendChild(entry);
        } catch {
          document.getElementById("root").textContent =
            "无法展开本机核对页。请用新版浏览器打开，或重新生成核对页。原件和草稿仍保留在本机。";
        }
      })();`;
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss(), mode === "review" && compactReview(), viteSingleFile()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
      cn: path.resolve(__dirname, "./src/lib/utils.ts"),
    },
  },
  build: {
    emptyOutDir: false,
    outDir: "dist",
    rollupOptions: {
      input: path.resolve(__dirname, mode === "review" ? "review.html" : "pages.html"),
    },
  },
}));
