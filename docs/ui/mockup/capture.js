// Playwright snippet used to capture docs/ui/screens/mock-*.png. Serve this folder on
// 127.0.0.1:8765 first (any static server), then run it with a Playwright `page`.
async (page) => {
  const out = "D:/Projects/OOM-Analyzer/docs/ui/screens/";
  const views = [
    ["01-story", "story"],
    ["02-threads-collapsed", "threads"],
    ["03-threads-expanded", "threads-open"],
    ["04-threads-flow", "flow"],
    ["05-code", "code"],
    ["06-palette", "palette"],
  ];
  await page.setViewportSize({ width: 1440, height: 900 });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  for (const theme of ["dark", "light"]) {
    for (const [name, hash] of views) {
      await page.goto(`http://127.0.0.1:8765/index.html?theme=${theme}#x`);
      await page.evaluate((h) => { location.hash = h; }, hash);
      await page.waitForTimeout(350);
      await page.screenshot({ path: `${out}mock-${name}-${theme}.png` });
    }
  }
  await page.goto("http://127.0.0.1:8765/index.html?theme=light&mode=plain#x");
  await page.evaluate(() => { location.hash = "story"; });
  await page.waitForTimeout(350);
  await page.screenshot({ path: `${out}mock-07-story-plain-light.png` });
  return errors;
}
