// Regression checks for the share viewer's Markdown fence preview and segmented source toggle.
// Executes the shipped functions from viewer.js against a minimal DOM; no duplicated logic.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const source = readFileSync(
  new URL("../crates/sheprd-relay/src/viewer/assets/viewer.js", import.meta.url),
  "utf8",
);

const names = [
  "copyButton",
  "sizeOpening",
  "sizeClose",
  "renderInline",
  "isMarkdownFence",
  "renderCodeBlock",
  "splitTableRow",
  "isTableSeparator",
  "matchFenceOpen",
  "isFenceClose",
  "matchListItem",
  "isSpecialBlock",
  "renderMarkdown",
];

const sizeConstants = source.match(/^  const (?:SIZES|MAX_SIZE_\w+) = .*;$/gm);
const extracted = sizeConstants.join("\n") + "\n" + names
  .map((name) => {
    const match = source.match(
      new RegExp(`^  function ${name}\\([^\\n]*\\) \\{[\\s\\S]*?^  \\}`, "m"),
    );
    assert.ok(match, `missing production function ${name}`);
    return match[0];
  })
  .join("\n\n");

class TextNode {
  constructor(text) {
    this.nodeType = 3;
    this.textContent = String(text);
  }
}

class Element {
  constructor(tag) {
    this.nodeType = 1;
    this.tagName = tag.toUpperCase();
    this.className = "";
    this.style = {};
    this.dataset = {};
    this.attributes = new Map();
    this.children = [];
    this.listeners = new Map();
    this.hidden = false;
    this.type = "";
    this.start = 1;
  }

  set textContent(value) {
    this.children = value === "" ? [] : [new TextNode(value)];
  }

  get textContent() {
    return this.children.map((child) => child.textContent).join("");
  }

  get lastChild() {
    return this.children.length ? this.children[this.children.length - 1] : null;
  }

  appendChild(node) {
    this.children.push(node);
    return node;
  }

  append(...nodes) {
    for (const node of nodes) {
      this.children.push(typeof node === "string" ? new TextNode(node) : node);
    }
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  addEventListener(event, handler) {
    const list = this.listeners.get(event) || [];
    list.push(handler);
    this.listeners.set(event, list);
  }

  click() {
    for (const handler of this.listeners.get("click") || []) {
      handler({ target: this });
    }
  }
}

function walk(node, predicate, out = []) {
  if (node.nodeType !== 1) return out;
  if (predicate(node)) out.push(node);
  for (const child of node.children) walk(child, predicate, out);
  return out;
}

function createHarness() {
  const copied = [];
  const context = vm.createContext({
    document: {
      createElement: (tag) => new Element(tag),
      createTextNode: (text) => new TextNode(text),
    },
    navigator: {
      clipboard: {
        writeText: async (text) => {
          copied.push(text);
        },
      },
    },
    setTimeout: () => 1,
    clearTimeout: () => {},
  });
  vm.runInContext(extracted, context);
  return {
    copied,
    render(markdown, opts = null) {
      const root = new Element("div");
      context.renderMarkdown(root, markdown, opts);
      return root;
    },
  };
}

test("nested size spans scale against the prose", () => {
  const root = createHarness().render(":huge[Hello :giant[world]]");
  const spans = walk(root, (el) => el.tagName === "SPAN");
  assert.deepEqual(spans.map((span) => span.style.fontSize), ["2em", "1.5em"]);
  assert.equal(root.textContent, "Hello world");
});

test("a streaming reply reuses unchanged text and drops superseded drafts", async () => {
  const worker = readFileSync(
    new URL("../crates/sheprd-relay/src/viewer/assets/worker.js", import.meta.url),
    "utf8",
  );
  const reads = [];
  const context = vm.createContext({
    self: {},
    setTimeout, clearTimeout,
    postMessage: () => context.listen({ data: "rendered" }),
    richText(text) {
      reads.push(text);
      return JSON.stringify({ text });
    },
  });
  vm.runInContext(worker.replace(/^import .*;$/m, ""), context);
  for (const draft of ["A", "AB", "A"]) {
    const entries = ["stable", draft].map((text, id) => ({ id, kind: { type: "agent", text } }));
    await context.present({ entries }, "live", "1");
    assert.equal(entries[1].kind.rich.text, draft);
  }
  assert.deepEqual(reads, ["stable", "A", "AB", "A"]);
});

test("markdown fences default to rendered preview with Preview/Source segment and Copy source", async () => {
  const { render, copied } = createHarness();
  const inner = [
    "# Task: Build a monorepo",
    "",
    "## Inputs",
    "- Primary: `<OWNER>/<REPO>`",
    "  - Nested A",
    "  - Nested B",
    "",
    "1. **Read-only.** Never push.",
    "2. **Guarded.** In this order:",
    "   - Turn off Actions",
    "   - Add guard:",
    "     `if: vars.LIVE == 'true'`",
    "3. **Ask first.**",
  ].join("\n");
  const root = render("Intro\n\n```markdown\n" + inner + "\n```", {
    entryId: 7,
    blockCounter: { count: 0 },
    markdownSourceBlocks: new Set(),
    depth: 0,
  });

  const cards = walk(root, (el) => el.dataset.markdownCard === "true");
  assert.equal(cards.length, 1);
  const card = cards[0];
  assert.equal(card.dataset.view, "preview");

  const buttons = walk(card, (el) => el.tagName === "BUTTON");
  const previewBtn = buttons.find((b) => b.textContent === "Preview");
  const sourceBtn = buttons.find((b) => b.textContent === "Source");
  const copyBtn = buttons.find((b) => b.textContent === "Copy source");
  assert.ok(previewBtn && sourceBtn && copyBtn);
  assert.equal(previewBtn.getAttribute("aria-pressed"), "true");
  assert.equal(sourceBtn.getAttribute("aria-pressed"), "false");

  const previewPane = walk(card, (el) => el.className.includes("md-preview"))[0];
  const pre = walk(card, (el) => el.tagName === "PRE")[0];
  assert.equal(previewPane.hidden, false);
  assert.equal(pre.hidden, true);

  // Rendered preview contains headings, bold, inline code, and nested lists.
  assert.equal(walk(previewPane, (el) => el.tagName === "H3")[0].textContent, "Task: Build a monorepo");
  assert.equal(walk(previewPane, (el) => el.tagName === "H4")[0].textContent, "Inputs");
  const topLists = previewPane.children.filter((el) => el.tagName === "UL" || el.tagName === "OL");
  assert.equal(topLists.length, 2);
  assert.equal(topLists[0].tagName, "UL");
  assert.equal(topLists[0].children.length, 1);
  assert.equal(walk(topLists[0].children[0], (el) => el.tagName === "UL").length, 1);
  assert.equal(topLists[1].tagName, "OL");
  assert.equal(topLists[1].children.length, 3);
  const nestedInSecond = walk(topLists[1].children[1], (el) => el.tagName === "UL");
  assert.equal(nestedInSecond.length, 1);
  assert.equal(nestedInSecond[0].children.length, 2);
  assert.ok(nestedInSecond[0].children[1].textContent.includes("if: vars.LIVE == 'true'"));

  // Copy source copies exact raw markdown even while viewing Preview.
  copyBtn.click();
  await Promise.resolve();
  assert.deepEqual(copied, [inner]);
  assert.equal(copyBtn.textContent, "Copied");

  // Switching to Source reveals raw source and hides preview.
  sourceBtn.click();
  assert.equal(card.dataset.view, "source");
  assert.equal(previewBtn.getAttribute("aria-pressed"), "false");
  assert.equal(sourceBtn.getAttribute("aria-pressed"), "true");
  assert.equal(previewPane.hidden, true);
  assert.equal(pre.hidden, false);
  assert.equal(pre.textContent, inner);

  // Copy source still copies exact raw markdown in Source mode.
  copyBtn.click();
  await Promise.resolve();
  assert.deepEqual(copied, [inner, inner]);

  // Switching back to Preview restores preview.
  previewBtn.click();
  assert.equal(card.dataset.view, "preview");
  assert.equal(previewPane.hidden, false);
  assert.equal(pre.hidden, true);
});

test("md and uppercase MARKDOWN fences also preview and preserve Source state within an epoch", () => {
  const { render } = createHarness();
  const sourceBlocks = new Set();
  const text = "```MD\n# First\n```\n\n```MARKDOWN\n# Second\n```";

  const first = render(text, {
    epoch: 1,
    entryId: 42,
    blockCounter: { count: 0 },
    markdownSourceBlocks: sourceBlocks,
    depth: 0,
  });
  const firstCards = walk(first, (el) => el.dataset.markdownCard === "true");
  assert.equal(firstCards.length, 2);
  const secondSourceBtn = walk(firstCards[1], (el) => el.tagName === "BUTTON" && el.textContent === "Source")[0];
  secondSourceBtn.click();
  assert.ok(sourceBlocks.has("1:42:1"));

  // Re-render the same entry in the same epoch: card 0 stays Preview, card 1 stays Source.
  const second = render(text, {
    epoch: 1,
    entryId: 42,
    blockCounter: { count: 0 },
    markdownSourceBlocks: sourceBlocks,
    depth: 0,
  });
  const secondCards = walk(second, (el) => el.dataset.markdownCard === "true");
  assert.equal(secondCards[0].dataset.view, "preview");
  assert.equal(secondCards[1].dataset.view, "source");
  assert.equal(walk(secondCards[1], (el) => el.tagName === "PRE")[0].textContent, "# Second");

  // A new epoch with renumbered entries must not inherit the old epoch's Source selection.
  const nextEpoch = render(text, {
    epoch: 2,
    entryId: 42,
    blockCounter: { count: 0 },
    markdownSourceBlocks: sourceBlocks,
    depth: 0,
  });
  const nextEpochCards = walk(nextEpoch, (el) => el.dataset.markdownCard === "true");
  assert.equal(nextEpochCards[0].dataset.view, "preview");
  assert.equal(nextEpochCards[1].dataset.view, "preview");
});

test("parent list item continuation after a nested list stays in the same list", () => {
  const { render } = createHarness();
  const markdown = [
    "- Parent",
    "    - Child",
    "  Parent continued",
    "  Second continuation line",
    "- Next",
  ].join("\n");
  const root = render(markdown);

  // One top-level <ul> with two <li> items: Parent and Next.
  assert.equal(root.children.length, 1);
  const ul = root.children[0];
  assert.equal(ul.tagName, "UL");
  assert.equal(ul.children.length, 2);

  const parentLi = ul.children[0];
  assert.equal(parentLi.tagName, "LI");
  const nestedUls = parentLi.children.filter((el) => el.tagName === "UL");
  assert.equal(nestedUls.length, 1);
  assert.equal(nestedUls[0].children.length, 1);
  assert.equal(nestedUls[0].children[0].textContent, "Child");

  const continuationPs = parentLi.children.filter((el) => el.tagName === "P");
  assert.equal(continuationPs.length, 1);
  assert.equal(continuationPs[0].textContent, "Parent continued\nSecond continuation line");

  const nextLi = ul.children[1];
  assert.equal(nextLi.tagName, "LI");
  assert.equal(nextLi.textContent, "Next");
});

test("non-markdown fences keep normal code block layout without a segment switch", () => {
  const { render } = createHarness();
  const root = render("```rust\nfn main() {}\n```\n\n```diff\n+added\n-removed\n```");
  assert.equal(walk(root, (el) => el.dataset.markdownCard === "true").length, 0);
  assert.equal(walk(root, (el) => el.className.includes("md-segment")).length, 0);
  const copyButtons = walk(root, (el) => el.tagName === "BUTTON");
  assert.deepEqual(copyButtons.map((b) => b.textContent), ["Copy code", "Copy code"]);
});

test("nested markdown fences stay plain code blocks to keep recursion bounded", () => {
  const { render } = createHarness();
  const text = "````markdown\n# Outer\n\n```markdown\n# Inner\n```\n````";
  const root = render(text, {
    entryId: 1,
    blockCounter: { count: 0 },
    markdownSourceBlocks: new Set(),
    depth: 0,
  });
  const mdCards = walk(root, (el) => el.dataset.markdownCard === "true");
  assert.equal(mdCards.length, 1);
  const previewPane = walk(mdCards[0], (el) => el.className.includes("md-preview"))[0];
  const innerPres = walk(previewPane, (el) => el.tagName === "PRE");
  assert.equal(innerPres.length, 1);
  assert.equal(innerPres[0].textContent, "# Inner");
});

test("markdown preview never emits anchor or image elements and handles unclosed streaming fences", () => {
  const { render } = createHarness();
  const text = [
    "```markdown",
    "# [Click](javascript:alert(1)) ![x](https://evil.test/p.png)",
    "<script>alert(1)</script>",
    "",
    "5. Starts at five",
    "6. Continues at six",
  ].join("\n");
  const root = render(text);
  assert.equal(walk(root, (el) => el.tagName === "A" || el.tagName === "IMG" || el.tagName === "SCRIPT").length, 0);
  const previewPane = walk(root, (el) => el.className.includes("md-preview"))[0];
  const ol = walk(previewPane, (el) => el.tagName === "OL")[0];
  assert.equal(ol.start, 5);
  assert.equal(ol.children.length, 2);
});
