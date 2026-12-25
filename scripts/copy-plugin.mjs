import fs from "node:fs";
import path from "node:path";

const [pluginDir, outDir] = process.argv.slice(2);
if (!pluginDir || !outDir) {
  console.error("Usage: node scripts/copy-plugin.mjs <pluginDir> <outDir>");
  process.exit(1);
}

const files = ["manifest.json", "main.js", "styles.css"];
fs.mkdirSync(outDir, { recursive: true });
for (const file of files) {
  const src = path.join(pluginDir, "dist", file);
  if (fs.existsSync(src)) {
    fs.copyFileSync(src, path.join(outDir, file));
  }
}
