import type { NextConfig } from "next";
import MonacoWebpackPlugin from "monaco-editor-webpack-plugin";

const nextConfig: NextConfig = {
  // Lets the production Docker image (infra/docker/frontend.Dockerfile)
  // copy just .next/standalone + .next/static + public/, instead of the
  // whole node_modules tree.
  output: "standalone",
  webpack(config, { isServer }) {
    // Monaco (the live-class integrated IDE's editor, components/live/
    // IdePanel.tsx) is browser-only — self-hosted here rather than
    // loaded from a public CDN at runtime (the @monaco-editor/react
    // default), so this frontend has no runtime dependency on a third
    // party just to render the editor. This plugin emits Monaco's own
    // worker bundles and CSS as ordinary webpack assets; pairs with
    // `loader.config({ monaco })` in lib/live/monacoSetup.ts, which points
    // @monaco-editor/react at this bundled copy instead of fetching one.
    if (!isServer) {
      config.plugins.push(
        new MonacoWebpackPlugin({
          languages: ["cpp", "java", "python"],
        }),
      );
    }
    return config;
  },
};

export default nextConfig;
