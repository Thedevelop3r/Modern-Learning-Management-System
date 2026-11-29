// Installs the live-class IDE's languages into the `piston` service, which
// ships with none. compose.yaml's one-shot `piston-setup` service runs it on
// every `up` (PISTON_HOST=piston); to re-run it by hand:
//
//   docker compose run --rm piston-setup
//
// Piston's image has no package-manager CLI and an old Node without
// `fetch`, so this talks to its own HTTP API (`POST /api/v2/packages`)
// with the `http` module. `gcc` provides both C and C++. Already-installed
// packages are skipped, so re-running it is harmless.
"use strict";

const http = require("http");

const HOST = process.env.PISTON_HOST || "localhost";

const PACKAGES = [
  ["python", "3.12.0"],
  ["gcc", "10.2.0"],
  ["java", "15.0.2"],
];

function call(method, path, body) {
  return new Promise((resolve, reject) => {
    const data = body ? JSON.stringify(body) : undefined;
    const headers = data ? { "content-type": "application/json", "content-length": Buffer.byteLength(data) } : {};
    const req = http.request({ host: HOST, port: 2000, method, path, headers }, (res) => {
      let text = "";
      res.on("data", (chunk) => (text += chunk));
      res.on("end", () => resolve({ status: res.statusCode, text }));
    });
    req.on("error", reject);
    if (data) req.write(data);
    req.end();
  });
}

// Piston has no healthcheck, so `depends_on` only orders container start;
// wait here until its API actually answers.
async function waitForPiston() {
  for (let attempt = 1; ; attempt += 1) {
    try {
      const res = await call("GET", "/api/v2/packages");
      if (res.status === 200) return res;
    } catch (_) {
      // not listening yet
    }
    if (attempt >= 60) throw new Error(`piston at ${HOST}:2000 did not come up`);
    await new Promise((r) => setTimeout(r, 1000));
  }
}

(async () => {
  const listed = await waitForPiston();
  const installed = new Set(
    JSON.parse(listed.text)
      .filter((p) => p.installed)
      .map((p) => `${p.language}@${p.language_version}`),
  );
  let failed = 0;
  for (const [language, version] of PACKAGES) {
    if (installed.has(`${language}@${version}`)) {
      console.log(`${language} ${version}: already installed`);
      continue;
    }
    process.stdout.write(`${language} ${version}: installing... `);
    const result = await call("POST", "/api/v2/packages", { language, version });
    if (result.status === 200) {
      console.log("done");
    } else {
      failed += 1;
      console.log(`failed (${result.status}) ${result.text}`);
    }
  }
  const runtimes = JSON.parse((await call("GET", "/api/v2/runtimes")).text);
  console.log("runtimes:", runtimes.map((r) => `${r.language} ${r.version}`).join(", "));
  process.exit(failed ? 1 : 0);
})().catch((error) => {
  console.error(error.message);
  process.exit(1);
});
