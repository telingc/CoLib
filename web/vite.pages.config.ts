import path from "path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss(), viteSingleFile()],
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
