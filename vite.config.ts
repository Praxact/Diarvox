import path from "path"
import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite"

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  build: {
    target: "baseline-widely-available",
    chunkSizeWarningLimit: 1000,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: "react-vendor", test: /[\\/]node_modules[\\/](react|react-dom)[\\/]/ },
            { name: "livekit-vendor", test: /[\\/]node_modules[\\/](livekit-client|@livekit)[\\/]/ },
            { name: "motion-vendor", test: /[\\/]node_modules[\\/](motion)[\\/]/ },
            {
              name: "ui-vendor",
              test: /[\\/]node_modules[\\/](radix-ui|lucide-react|class-variance-authority|clsx|tailwind-merge)[\\/]/,
            },
          ],
        },
      },
    },
  },
})
