import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { JSDOM, VirtualConsole } from "jsdom";

const build = new URL("./Resources/Web-build/", import.meta.url);
const resources = new URL("./Resources/Web/", import.meta.url);
const [script, style] = await Promise.all([
  readFile(new URL("visits.js", build), "utf8"),
  readFile(new URL("visits.css", build), "utf8"),
]);

if (/<\/script/i.test(script) || /<\/style/i.test(style)) {
  throw new Error("The iPhone frontend contains an HTML closing tag inside an inline resource.");
}
const scriptHash = createHash("sha256").update(script).digest("base64");
const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'sha256-${scriptHash}'; style-src 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'">
<title>tuldMi · Visits</title>
<style>${style}</style>
</head>
<body>
<div id="root"></div>
<script>${script}</script>
</body>
</html>
`;

// Exercise the exact bundled page and the same bridge calls the phone expects.
const errors = [];
const virtualConsole = new VirtualConsole();
virtualConsole.on("jsdomError", (error) => errors.push(error));
let ready = false;
let action;
const { window } = new JSDOM(html, {
  runScripts: "dangerously",
  pretendToBeVisual: true,
  virtualConsole,
  beforeParse(window) {
    window.matchMedia = () => ({ matches: false, addEventListener() {} });
    window.TuldMi = {
      snapshot: () => '{"locked":true,"message":null}',
      action: (name) => { action = name; },
      lockedScreenReady: () => { ready = true; },
    };
  },
});
try {
  const until = Date.now() + 5000;
  let unlock;
  while (Date.now() < until && !errors.length) {
    unlock = [...window.document.querySelectorAll("button")]
      .find((button) => button.textContent.trim() === "Unlock visits");
    if (ready && unlock) break;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  if (errors.length) throw errors[0];
  if (!ready || !unlock) throw new Error("The bundled iPhone unlock screen did not render.");
  unlock.click();
  if (action !== "unlock") throw new Error("The bundled iPhone unlock button did not call the bridge.");
} finally {
  window.close();
}

await mkdir(resources, { recursive: true });
await writeFile(new URL("index.html", resources), html);
console.log("Verified the bundled iPhone unlock screen and bridge.");
