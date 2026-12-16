import path from "path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      name: "colib-scroll-lock-css",
      apply: "build",
      transform(source, id) {
        // esbuild inlines this CSS string as a multiline template in panel.html.
        if (id.includes("/react-remove-scroll-bar/"))
          return source.replaceAll("\\n  \\n", "\\n\\n");
      },
    },
    viteSingleFile(),
  ],
  resolve: {
    alias: [
      { find: "@", replacement: path.resolve(__dirname, "./src") },
      { find: "cn", replacement: path.resolve(__dirname, "./src/lib/utils.ts") },
      { find: /^pdfjs-dist$/, replacement: "pdfjs-dist/build/pdf.min.mjs" },
      {
        find: /^pdfjs-dist\/build\/pdf\.worker\.mjs$/,
        replacement: "pdfjs-dist/build/pdf.worker.min.mjs",
      },
    ],
  },
  build: {
    // The MCP host supports the project's TS target. Preserve PDF.js native
    // private fields instead of shipping hundreds of WeakMap helpers.
    target: "es2022",
    emptyOutDir: false,
    outDir: "dist",
    rollupOptions: {
      input: path.resolve(__dirname, "panel.html"),
    },
  },
});
