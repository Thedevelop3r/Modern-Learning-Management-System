import type { NextConfig } from "next";
import MonacoWebpackPlugin from "monaco-editor-webpack-plugin";

function buildContentSecurityPolicy(): string {
  const scheme = process.env.NEXT_PUBLIC_API_SCHEME ?? "http";
  const wsScheme = scheme === "https" ? "wss" : "ws";

  const connectSources = new Set<string>(["'self'"]);
  const mediaSources = new Set<string>(["'self'", "blob:"]);
  const imgSources = new Set<string>(["'self'", "data:", "blob:"]);

  const addOrigin = (raw: string | undefined, { includeWs = false, media = false } = {}) => {
    const trimmed = raw?.trim();
    if (!trimmed) return;
    const origin = trimmed.includes("://") ? trimmed : `${scheme}://${trimmed}`;
    connectSources.add(origin);
    if (includeWs) {
      connectSources.add(origin.replace(/^https?:\/\//, `${wsScheme}://`));
    }
    if (media) {
      mediaSources.add(origin);
      imgSources.add(origin);
    }
  };

  if (process.env.NEXT_PUBLIC_API_HOST_TEMPLATE) {
    const wildcardHost = process.env.NEXT_PUBLIC_API_HOST_TEMPLATE.replace("{tenant}", "*");
    addOrigin(wildcardHost, { includeWs: true });
  }
  addOrigin(process.env.NEXT_PUBLIC_DEV_TENANT_HOST, { includeWs: true });
  addOrigin(process.env.NEXT_PUBLIC_PLATFORM_API_ORIGIN);
  addOrigin(process.env.NEXT_PUBLIC_PLATFORM_API_HOST);
  addOrigin(process.env.NEXT_PUBLIC_SFU_WS_ORIGIN, { includeWs: true });
  addOrigin(process.env.NEXT_PUBLIC_S3_ORIGIN, { media: true });

  for (const extra of (process.env.NEXT_PUBLIC_CSP_CONNECT_EXTRA ?? "").split(/\s+/)) {
    if (extra) connectSources.add(extra);
  }

  // Local development defaults (Docker Compose / localhost ports for API, SFU, RustFS).
  if (scheme === "http") {
    connectSources.add("http://localhost:*");
    connectSources.add("ws://localhost:*");
    connectSources.add("http://*.modernlms.localhost:*");
    connectSources.add("ws://*.modernlms.localhost:*");
    connectSources.add("http://rustfs:9000");
    mediaSources.add("http://localhost:*");
    mediaSources.add("http://rustfs:9000");
    imgSources.add("http://localhost:*");
    imgSources.add("http://rustfs:9000");
  }

  return [
    "default-src 'self'",
    "script-src 'self' 'unsafe-inline' 'unsafe-eval'",
    "style-src 'self' 'unsafe-inline'",
    `img-src ${[...imgSources].join(" ")}`,
    `media-src ${[...mediaSources].join(" ")}`,
    "font-src 'self' data:",
    "worker-src 'self' blob:",
    `connect-src ${[...connectSources].join(" ")}`,
    "frame-ancestors 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "object-src 'none'",
  ].join("; ");
}

const nextConfig: NextConfig = {
  // Lets the production Docker image (infra/docker/frontend.Dockerfile)
  // copy just .next/standalone + .next/static + public/, instead of the
  // whole node_modules tree.
  output: "standalone",
  async headers() {
    return [
      {
        source: "/:path*",
        headers: [
          { key: "Content-Security-Policy", value: buildContentSecurityPolicy() },
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
          { key: "X-Frame-Options", value: "DENY" },
          {
            key: "Permissions-Policy",
            value: "camera=(self), microphone=(self), display-capture=(self), geolocation=()",
          },
        ],
      },
    ];
  },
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
