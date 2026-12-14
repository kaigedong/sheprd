// See website/README.md for setup. No server or network required during tests.
const assert = require("node:assert/strict");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");

const home = process.env.SHEPRD_SITE_URL || pathToFileURL(path.resolve(__dirname, "../site/index.html")).href;
const screenshots = process.env.SHEPRD_SITE_SCREENSHOTS;
const platforms = [
  [1360, "Macintosh", "macOS", "mac"],
  [1024, "Windows NT 10.0", "Windows", "win"],
  [768, "Macintosh", "iOS", "phone"],
  [390, "iPhone", "iOS", "phone"],
  [360, "Linux Android", "Android", "phone"],
  [320, "Linux x86_64", "Linux", "linux"],
];

async function check(browser, [width, userAgent, platform, panel]) {
  const page = await browser.newPage({
    viewport: { width, height: 900 }, userAgent, hasTouch: panel === "phone", reducedMotion: "reduce",
  });
  // iPadOS Safari sends a desktop user agent.
  if (width === 768) await page.addInitScript(() => Object.defineProperty(navigator, "maxTouchPoints", { value: 5 }));
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("https://api.github.com/**", route => route.fulfill({ json: { stargazers_count: 1234 } }));
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async text => { window.copied = text; } } });
  });
  const find = selector => page.locator(selector);
  async function capture(name, selector) {
    if (!screenshots) return;
    if (selector) await find(selector).evaluate(el => el.scrollIntoView());
    await page.screenshot({ path: path.join(screenshots, name + "-" + width + ".png") });
  }
  await page.goto(home);
  assert.equal(await find(".ins-os [aria-pressed=true]").innerText(), platform);
  const rows = await page.evaluate(() => window.Sheprd.FEATURES);
  assert.equal(await find("#ft-body tr").count(), rows.length);
  assert.equal(await find("#ft-cards .fc-item").count(), rows.length);
  assert(await find("#p-" + panel).isVisible());
  assert.equal(await find(".store").isVisible(), panel === "phone");
  const appStore = find('#hero-install a[href="/ios/"]');
  assert.equal(await appStore.isVisible(), platform === "iOS");
  if (platform === "iOS") {
    assert.equal(await find(".store").evaluate(a => new URL(a.href).pathname), "/testflight/");
    assert.match(await find(".store").innerText(), /TestFlight beta/);
  }
  assert.equal(await find(".ins-cmd").isVisible(), panel !== "phone");
  await find(".spread img").evaluateAll(images => Promise.all(images.map(i => i.decode())));
  await capture("home");
  for (const [os, target] of [["iOS", "/testflight/"], ["Android", "/android/"]]) {
    await find(".ins-os").getByText(os, { exact: true }).click();
    assert.equal(await find(".store").evaluate(a => new URL(a.href).pathname), target);
    assert.equal(await appStore.isVisible(), os === "iOS");
  }
  await find(".ins-os").getByText("Windows").click();
  await find(".ins-copy").click();
  assert.equal(await page.evaluate(() => window.copied), await find("#p-win code").textContent());

  for (const button of await find(".views button").all()) {
    await button.click();
    await find(".spread img").evaluateAll(images => Promise.all(images.map(i => i.decode())));
    assert.equal(await button.getAttribute("aria-pressed"), "true");
  }
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  if (width === 1360 || width === 390) {
    await page.goto(home + "#tour-sharing");
    await page.reload();
    await find("#story-sharing").waitFor();
    const controls = await find(".switches").boundingBox();
    assert(controls.y >= 0 && controls.y + controls.height <= page.viewportSize().height);
    await find("#topic-sharing").press("ArrowRight");
    assert.equal(new URL(page.url()).hash, "#tour-mobile");
    for (const topic of await find(".switches button").all()) {
      await topic.click();
      const id = await topic.getAttribute("aria-controls");
      const story = find("#" + id);
      assert(await story.isVisible());
      for (const button of await story.locator("figcaption button").all()) {
        await button.click();
        const image = story.locator("img:visible");
        await image.evaluate(img => img.decode());
        const ratio = await image.evaluate(img => (img.width / img.height) / (img.naturalWidth / img.naturalHeight));
        assert(Math.abs(ratio - 1) < 0.01, id + " screenshot stretched at " + width);
        if (await button.innerText() === "Write a brief") await capture("tour", "#tour");
        await image.click();
        await find("dialog img").evaluate(img => img.decode());
        await page.keyboard.press("Escape");
      }
    }
    await find("#story-history .jump").click();
    assert.equal(await find("#ft-area").inputValue(), "usage");
    await find(".clear-filter").click();
    const visible = find("#ft-body tr:not([hidden])");
    assert.equal(await visible.count(), 10);
    await find(".expand-list").click();
    assert.equal(await visible.count(), await find("#ft-body tr").count());
    await find(".expand-list").click();
    await find("#ft-chips").getByText("In source").click();
    await find("#ft-q").fill("MCP");
    assert(await visible.count() >= 2);
    await capture("directory", "#features");
    await find(".clear-filter").click();
    await find("#ft-q").fill("Android app");
    assert.match(await visible.textContent(), /Closed beta/);
    await find("#play").click();
    assert.equal(await find(".trace").first().evaluate(e => e.getAnimations().length), 0);
    await capture("tools", "#tools");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.waitForFunction(() => document.getElementById("play").textContent.includes("Play again"));
    await find("#play").click();
    assert.equal(await find(".trace").first().evaluate(e => e.getAnimations().length), 1);
    await find("#play").click();
    assert.equal(await find(".trace").first().evaluate(e => e.getAnimations().length), 0);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await find("#t-review").click();
    assert(await find("#p-review").isVisible());
    await find("#tab-teleport").click();
    assert(await find("#panel-teleport").isVisible());
  }
  assert.deepEqual(errors, []);
  await page.close();
  console.log(width, platform, "passed");
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.SHEPRD_TEST_CHROMIUM });
  try {
    await Promise.all(platforms.map(profile => check(browser, profile)));
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
