import solid from "@solidjs/vite-plugin";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, type Plugin } from "vite";

// Some webOS releases serve packaged app files with an empty Content-Type. Chromium rejects module
// scripts without a JavaScript MIME type (and blocks them over file://), which leaves a grey
// screen, while classic scripts load either way. Emit one IIFE bundle and load it with a deferred
// classic tag so it still runs after #root exists. `crossorigin` is dropped from both tags because
// these files are same-package local files and CORS mode adds nothing but another way to fail.
function classicScriptTags(): Plugin {
  return {
    name: "magic-mapper:classic-script-tags",
    apply: "build",
    enforce: "post",
    transformIndexHtml(html) {
      const output = html
        .replace(/<script type="module" crossorigin src=/g, "<script defer src=")
        .replace(/<link rel="stylesheet" crossorigin href=/g, '<link rel="stylesheet" href=');
      if (/type="module"|crossorigin/.test(output)) {
        throw new Error("index.html still loads a module script; update classicScriptTags");
      }
      return output;
    },
  };
}

export default defineConfig({
  base: "./",
  plugins: [solid(), tailwindcss(), classicScriptTags()],
  build: {
    emptyOutDir: true,
    modulePreload: false,
    outDir: "build/web",
    rollupOptions: {
      output: { format: "iife" },
    },
    target: "chrome68",
  },
});
