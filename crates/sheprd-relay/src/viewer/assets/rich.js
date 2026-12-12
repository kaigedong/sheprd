// What a Sheprd chat draws in an agent's reply beyond Markdown, for the
// shared-session page: bubble effects, interaction cards, action buttons,
// suggested next messages, screen effects, and wizz (docs/rich-chat.md).
// The worker reads each reply into blocks (sheprd-share-viewer's `rich`
// module); this draws them. Everything is the shared agent's text, so it
// becomes text and formatting nodes only: a button names its link and
// copies it, never follows it.
(() => {
  const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function copyText(value, button, label) {
    if (!navigator.clipboard?.writeText) return;
    navigator.clipboard.writeText(value).then(() => {
      button.dataset.copied = "true";
      if (label) label.textContent = "Copied";
      setTimeout(() => {
        delete button.dataset.copied;
        if (label) label.textContent = "Copy link";
      }, 1500);
    }).catch(() => {});
  }

  // A link's host, or the scheme for one without (mailto:, sheprd:).
  function destination(url) {
    try {
      const parsed = new URL(url);
      return parsed.host || parsed.protocol.replace(/:$/, "");
    } catch {
      return "";
    }
  }

  function expired(pill) {
    return pill.dataset.expires !== undefined && Date.now() / 1000 >= Number(pill.dataset.expires);
  }

  function expire(pill) {
    const label = pill.querySelector(".rich-button-label");
    pill.className = "rich-button rich-button-expired";
    pill.disabled = true;
    pill.title = "This link has expired";
    pill.replaceChildren(el("span", "rich-button-label", label ? label.textContent : ""));
    delete pill.dataset.expires;
  }

  // One check for every button still on the page that has yet to expire,
  // so a reply redrawn or removed leaves nothing behind.
  let expiryTimer = null;
  function watchExpiry() {
    if (expiryTimer !== null) return;
    expiryTimer = setInterval(() => {
      const waiting = document.querySelectorAll(".rich-button[data-expires]");
      for (const pill of waiting) if (expired(pill)) expire(pill);
      if (!document.querySelector(".rich-button[data-expires]")) {
        clearInterval(expiryTimer);
        expiryTimer = null;
      }
    }, 1000);
  }

  function buttons(block) {
    const row = el("div", "rich-buttons");
    block.buttons.forEach((button, index) => {
      const pill = el("button", index === 0 ? "rich-button rich-button-primary" : "rich-button");
      pill.type = "button";
      pill.title = `${button.url}\nShared pages don't open links. Click to copy it.`;
      pill.append(el("span", "rich-button-label", button.label));
      const host = destination(button.url);
      if (host) pill.append(el("span", "rich-button-host", host));
      const hint = el("span", "rich-button-hint", "Copy link");
      pill.append(hint);
      // A link past its expiry draws muted and does nothing, as in the apps,
      // including while the page stays open past it.
      pill.addEventListener("click", () => {
        if (expired(pill)) expire(pill);
        else copyText(button.url, pill, hint);
      });
      if (button.expires != null) {
        pill.dataset.expires = String(button.expires);
        if (expired(pill)) expire(pill);
        else watchExpiry();
      }
      row.append(pill);
    });
    return row;
  }

  function bubble(block, markdown, play) {
    const node = el("div", `rich-bubble rich-bubble-${block.effect}`);
    markdown(node, block.text);
    if (block.effect === "ink") {
      node.tabIndex = 0;
      node.title = "Invisible ink: hover or tap to read";
      node.addEventListener("click", () => node.classList.toggle("revealed"));
    }
    if (play) node.classList.add("rich-play");
    return node;
  }

  const KIND_LABELS = {
    countdown: "Countdown",
    diff: "Change to approve",
    drop: "File requested",
    modal: "Question",
    oauth: "Sign-in",
    otp: "Code requested",
    progress: "Progress",
    runbook: "Checklist",
    secret: "Secret requested",
    spotlight: "Highlight",
    urgent: "Action required"
  };

  // What a guest sees in place of what only the owner can give.
  const OWNER_ONLY = {
    oauth: "The owner completes this sign-in on their own computer.",
    otp: "The owner enters this code on their own computer.",
    secret: "The owner gives this secret on their own computer. Shared pages never see it.",
    drop: "The owner drops the file on their own computer."
  };

  function diffLines(text) {
    const pre = el("pre", "rich-diff");
    for (const line of text.split("\n")) {
      const row = el("span", "rich-diff-line", line || " ");
      if (line.startsWith("@@")) row.dataset.kind = "hunk";
      else if (line.startsWith("+")) row.dataset.kind = "add";
      else if (line.startsWith("-")) row.dataset.kind = "del";
      pre.append(row, document.createTextNode("\n"));
    }
    return pre;
  }

  function card(block, markdown) {
    const node = el("section", "rich-card");
    node.dataset.kind = block.kind;
    const head = el("header", "rich-card-head");
    head.append(el("span", "rich-card-kind", KIND_LABELS[block.kind] || block.kind));
    if (block.kind === "countdown" && block.seconds) {
      head.append(el("span", "rich-card-meta", `${block.seconds} s`));
    }
    if (block.kind === "progress") {
      const meta = block.done ? "Done" : block.percent != null ? `${block.percent}%` : "";
      if (meta) head.append(el("span", "rich-card-meta", meta));
    }
    node.append(head, el("div", "rich-card-title", block.title));

    if (block.kind === "progress") {
      const bar = el("div", "rich-progress");
      const fill = el("div", "rich-progress-fill");
      const percent = block.done ? 100 : block.percent;
      if (percent == null) bar.dataset.indeterminate = "true";
      else fill.style.width = `${percent}%`;
      bar.append(fill);
      node.append(bar);
      if (block.step) node.append(el("p", "rich-card-step", block.step));
    }
    if (block.kind === "spotlight" && (block.detail || block.step)) {
      node.append(el("p", "rich-card-step", [block.step, block.detail].filter(Boolean).join(" · ")));
    }
    if (block.kind === "drop" && block.detail) {
      node.append(el("p", "rich-card-step", `Accepts ${block.detail}`));
    }
    if (block.kind === "diff") {
      if (block.detail) node.append(el("p", "rich-card-file", block.detail));
      if (block.body) node.append(diffLines(block.body));
    } else if (block.body) {
      const prose = el("div", "rich-card-body");
      markdown(prose, block.body);
      node.append(prose);
    }
    if (block.steps && block.steps.length) {
      const list = el("ul", "rich-steps");
      for (const step of block.steps) {
        const item = el("li", "rich-step");
        item.dataset.done = String(step.done);
        item.append(el("span", "rich-step-box", step.done ? "✓" : ""));
        item.append(el("span", "rich-step-label", step.label));
        item.append(el("span", "rich-step-who", step.human ? "Owner" : "Agent"));
        list.append(item);
      }
      node.append(list);
    }
    if (block.choices && block.choices.length) {
      const row = el("div", "rich-choices");
      for (const choice of block.choices) row.append(el("span", "rich-choice", choice));
      node.append(row);
    }
    if (OWNER_ONLY[block.kind]) node.append(el("p", "rich-card-note", OWNER_ONLY[block.kind]));
    return node;
  }

  // Draws `rich` into `container`. `markdown(node, text)` draws Markdown;
  // `play(index)` says whether the block at `index` arrives live and moves.
  function render(container, rich, markdown, play) {
    rich.blocks.forEach((block, index) => {
      switch (block.type) {
        case "markdown": {
          const prose = el("div");
          markdown(prose, block.text);
          container.append(prose);
          break;
        }
        case "bubble":
          container.append(bubble(block, markdown, play(index)));
          break;
        case "buttons":
          container.append(buttons(block));
          break;
        case "interaction":
          container.append(card(block, markdown));
          break;
      }
    });
  }

  // The reply as text, as Copy gives it: what the page shows, with each
  // button's link and without the lines only Sheprd reads.
  function plain(rich) {
    return rich.blocks.map(block => {
      switch (block.type) {
        case "markdown":
        case "bubble":
          return block.text.trim();
        case "buttons":
          return block.buttons.map(button => `${button.label}: ${button.url}`).join("\n");
        case "interaction": {
          const lines = [block.title];
          if (block.detail) lines.push(block.detail);
          for (const step of block.steps || []) lines.push(`- [${step.done ? "x" : " "}] ${step.label}`);
          if (block.body) lines.push(block.body);
          if (block.choices && block.choices.length) lines.push(block.choices.join(" / "));
          return lines.join("\n");
        }
        default:
          return "";
      }
    }).filter(Boolean).join("\n\n");
  }

  // The suggested next messages under the latest reply. A guest only
  // watches, so they read as what the agent offers the owner.
  function next(container, suggestions) {
    container.replaceChildren();
    container.hidden = !suggestions || !suggestions.length;
    if (container.hidden) return;
    container.append(el("span", "rich-next-label", "Suggested next"));
    suggestions.forEach((text, index) => {
      container.append(el("span", index === 0 ? "rich-next rich-next-main" : "rich-next", text));
    });
  }

  // Screen effects over the conversation: short-lived particles, drawn with
  // the Web Animations API so nothing needs inline styles in the page.
  let playing = null;

  const COLORS = ["#ff5c7a", "#ffb547", "#ffe066", "#5ce1a6", "#5cb8ff", "#a78bfa"];

  function pick(list) {
    return list[Math.floor(Math.random() * list.length)];
  }

  function particle(layer, className, text) {
    const node = el("span", className, text);
    node.style.background = className.includes("glyph") ? "" : pick(COLORS);
    if (className.includes("glyph")) node.style.color = pick(COLORS);
    layer.append(node);
    return node;
  }

  function fall(layer, width, height, count, rise) {
    for (let i = 0; i < count; i += 1) {
      const node = rise ? particle(layer, "fx-balloon") : particle(layer, "fx-confetti");
      const x = Math.random() * width;
      const drift = (Math.random() - 0.5) * 160;
      const from = rise ? height + 40 : -30;
      const to = rise ? -80 : height + 30;
      node.animate(
        [
          { transform: `translate(${x}px, ${from}px) rotate(0deg)` },
          { transform: `translate(${x + drift}px, ${to}px) rotate(${rise ? 0 : 540}deg)` }
        ],
        { duration: 2200 + Math.random() * 1600, delay: Math.random() * 700, easing: rise ? "ease-out" : "ease-in", fill: "both" }
      );
    }
  }

  function burst(layer, x, y, count, delay, square) {
    for (let i = 0; i < count; i += 1) {
      const node = particle(layer, square ? "fx-pixel" : "fx-spark");
      const angle = (Math.PI * 2 * i) / count;
      const reach = 60 + Math.random() * 60;
      node.animate(
        [
          { transform: `translate(${x}px, ${y}px) scale(1)`, opacity: 1 },
          { transform: `translate(${x + Math.cos(angle) * reach}px, ${y + Math.sin(angle) * reach + 30}px) scale(0.4)`, opacity: 0 }
        ],
        { duration: 1100, delay, easing: "cubic-bezier(.2,.7,.3,1)", fill: "both" }
      );
    }
  }

  function hearts(layer, width, height) {
    for (let i = 0; i < 24; i += 1) {
      const node = particle(layer, "fx-glyph", "♥");
      const x = Math.random() * width;
      node.animate(
        [
          { transform: `translate(${x}px, ${height}px) scale(.6)`, opacity: 0 },
          { transform: `translate(${x}px, ${height * 0.7}px) scale(1)`, opacity: 1, offset: 0.2 },
          { transform: `translate(${x + (Math.random() - 0.5) * 80}px, ${height * 0.1}px) scale(1.3)`, opacity: 0 }
        ],
        { duration: 2600, delay: Math.random() * 1200, easing: "ease-out", fill: "both" }
      );
    }
  }

  function lasers(layer, width, height) {
    for (let i = 0; i < 8; i += 1) {
      const node = particle(layer, "fx-laser");
      const y = Math.random() * height;
      node.style.width = `${width}px`;
      node.animate(
        [
          { transform: `translate(${-width}px, ${y}px) rotate(${(Math.random() - 0.5) * 30}deg)`, opacity: 1 },
          { transform: `translate(${width}px, ${y}px) rotate(${(Math.random() - 0.5) * 30}deg)`, opacity: 0.2 }
        ],
        { duration: 700, delay: i * 260, easing: "linear", fill: "both" }
      );
    }
  }

  function rings(layer, width, height) {
    for (let i = 0; i < 4; i += 1) {
      const node = el("span", "fx-ring");
      layer.append(node);
      node.animate(
        [
          { transform: `translate(${width / 2}px, ${height / 2}px) scale(0)`, opacity: 0.8 },
          { transform: `translate(${width / 2}px, ${height / 2}px) scale(${Math.max(width, height) / 60})`, opacity: 0 }
        ],
        { duration: 1800, delay: i * 450, easing: "ease-out", fill: "both" }
      );
    }
  }

  function spotlight(layer, width, height) {
    const node = el("span", "fx-spotlight");
    layer.append(node);
    node.animate(
      [
        { transform: `translate(${width * 0.2}px, ${height * 0.3}px)`, opacity: 0 },
        { transform: `translate(${width * 0.7}px, ${height * 0.4}px)`, opacity: 1, offset: 0.3 },
        { transform: `translate(${width * 0.3}px, ${height * 0.6}px)`, opacity: 1, offset: 0.7 },
        { transform: `translate(${width * 0.5}px, ${height * 0.5}px)`, opacity: 0 }
      ],
      { duration: 3200, easing: "ease-in-out", fill: "both" }
    );
  }

  const SCREENS = {
    balloons: (layer, w, h) => fall(layer, w, h, 22, true),
    celebration: (layer, w, h) => {
      fall(layer, w, h, 70, false);
      burst(layer, w * 0.3, h * 0.35, 18, 300, false);
      burst(layer, w * 0.7, h * 0.3, 18, 800, false);
    },
    confetti: (layer, w, h) => fall(layer, w, h, 90, false),
    echo: rings,
    fireworks: (layer, w, h) => {
      for (let i = 0; i < 6; i += 1) {
        burst(layer, w * (0.15 + Math.random() * 0.7), h * (0.15 + Math.random() * 0.45), 22, i * 450, false);
      }
    },
    lasers,
    love: hearts,
    spotlight,
    zap: (layer, w, h) => {
      for (let i = 0; i < 5; i += 1) {
        burst(layer, w * (0.15 + Math.random() * 0.7), h * (0.2 + Math.random() * 0.4), 14, i * 380, true);
      }
    }
  };

  // Plays `name` over `host`. One plays at a time; one arriving while
  // another plays is dropped, as in the desktop chat.
  function screen(host, name) {
    const draw = SCREENS[name];
    if (!draw || playing || reducedMotion.matches) return;
    const layer = el("div", "fx-layer");
    layer.setAttribute("aria-hidden", "true");
    host.append(layer);
    const { width, height } = layer.getBoundingClientRect();
    draw(layer, width, height);
    playing = layer;
    setTimeout(() => {
      layer.remove();
      playing = null;
    }, 5000);
  }

  function wizz(node) {
    if (reducedMotion.matches || !node.animate) return;
    node.animate(
      [0, -10, 9, -8, 7, -5, 4, -2, 0].map(x => ({ transform: `translateX(${x}px)` })),
      { duration: 900, easing: "ease-out" }
    );
  }

  window.SheprdRich = { render, plain, next, screen, wizz, reducedMotion };
})();
