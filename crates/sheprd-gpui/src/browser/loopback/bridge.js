// Sheprd's loopback page bridge for local pages opened in the system browser
// (Linux Phase 1, and Wayland fallback). Mirrors browser/bridge.js's
// `window.sheprd` API (also `window.herdr`), posting the same JSON to
// `/p/<token>/.sheprd/send`.
//
// Nothing reaches an agent from the POST itself: Sheprd shows a confirmation
// card in its own window ("The page sent a result: <summary>. Send to agent?")
// that the page cannot fake.
(function () {
  "use strict";
  if (window.sheprd || window.herdr) {
    return;
  }
  var match = /^\/p\/([0-9a-f]{64})(?:\/|$)/.exec(String(location.pathname));
  if (!match) {
    return;
  }
  var endpoint = "/p/" + match[1] + "/.sheprd/send";
  var MAX_DATA_BYTES = 8192;
  function bytes(text) {
    return new TextEncoder().encode(text).length;
  }
  function notify(text) {
    var kit = window.SheprdKit || window.HerdrKit;
    if (kit && typeof kit.toast === "function") {
      kit.toast(text);
    }
  }
  var bridge = Object.freeze({
    available: true,
    maxDataBytes: MAX_DATA_BYTES,
    send: function (summary, data) {
      var message = { kind: "send", summary: String(summary == null ? "" : summary) };
      try {
        if (data !== undefined && data !== null) {
          var json = JSON.stringify(data);
          if (json === undefined || bytes(json) > MAX_DATA_BYTES) {
            return false;
          }
          message.data = data;
        } else if (!message.summary.replace(/[\s\u0000-\u001f\u007f-\u009f]/g, "")) {
          return false;
        }
        var payload = JSON.stringify(message);
        fetch(endpoint, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: payload,
          keepalive: true,
        })
          .then(function (response) {
            if (response.status === 202) {
              notify("Confirm in Sheprd to send to agent");
            } else {
              notify("Sheprd did not accept the result");
            }
          })
          .catch(function () {
            notify("Could not reach Sheprd");
          });
        return true;
      } catch (_) {
        return false;
      }
    },
  });
  // `herdr` is the bridge's name before the Sheprd rename; pages written
  // for it keep working.
  Object.defineProperty(window, "sheprd", { value: bridge });
  Object.defineProperty(window, "herdr", { value: bridge });
})();
