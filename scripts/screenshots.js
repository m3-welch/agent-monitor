// Turns the HTML frames from `cargo run --example screenshots` into PNGs.
// Usage: node scripts/screenshots.js docs/screenshots
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

(async () => {
  const dir = path.resolve(process.argv[2] || 'docs/screenshots');
  const browser = await chromium.launch();
  const page = await browser.newPage({ deviceScaleFactor: 2 });
  for (const f of fs.readdirSync(dir).filter((f) => f.endsWith('.html'))) {
    await page.goto('file://' + path.join(dir, f));
    const out = path.join(dir, f.replace(/\.html$/, '.png'));
    await page.locator('pre').screenshot({ path: out });
    console.log(out);
  }
  await browser.close();
})();
