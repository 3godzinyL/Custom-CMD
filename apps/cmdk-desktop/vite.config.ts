import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // `npm run dev` w przeglądarce: silnik dostarcza cmdk-devserver na porcie 1421.
    // Zostawiamy oryginalny nagłówek Host, bo serwer porównuje go z Origin.
    proxy: { "/ws": { target: "ws://127.0.0.1:1421", ws: true, changeOrigin: false } },
  },
  build: { target: "es2022", chunkSizeWarningLimit: 900 },
});
