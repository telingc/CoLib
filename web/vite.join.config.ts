import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import { createServer, defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";
import { readFileSync } from "node:fs";

const version = readFileSync(path.resolve(__dirname, "../src/client/VERSION"), "utf8").trim();

const alias = {
  "@": path.resolve(__dirname, "src"),
  cn: path.resolve(__dirname, "src/lib/utils.ts"),
};

export default defineConfig({
  plugins: [
    {
      // Render the same shadcn components as the panel, without shipping React
      // or requiring hydration before the public ZIP link is usable.
      name: "colib-static-join",
      transformIndexHtml: {
        order: "pre",
        async handler(html) {
          const server = await createServer({
            configFile: false,
            appType: "custom",
            resolve: { alias },
            server: { middlewareMode: true, hmr: false, watch: null },
            optimizeDeps: { noDiscovery: true },
          });
          try {
            const { renderJoin } = await server.ssrLoadModule("/src/join/JoinPage.tsx");
            return html.replace("<!--join-card-->", () => renderJoin(version));
          } finally {
            await server.close();
          }
        },
      },
    },
    tailwindcss(),
    viteSingleFile(),
  ],
  resolve: { alias },
  build: {
    target: "es2020",
    emptyOutDir: false,
    modulePreload: false,
    rollupOptions: { input: path.resolve(__dirname, "join.html") },
  },
});
