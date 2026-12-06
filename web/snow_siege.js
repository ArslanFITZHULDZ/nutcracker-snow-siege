// Snow Siege ↔ browser bridge (miniquad plugin).
// Implements every `ss_*` import declared in src/platform.rs:
// localStorage saves, fullscreen, page visibility, touch detection,
// gamepads, viewport size, loading overlay, WebGL context loss, haptics.
// Loaded after mq_js_bundle.js and before `load("game.wasm")`.
"use strict";

(function () {
  var contextLost = false;
  var storageOk = (function () {
    try {
      var k = "__ss_probe";
      window.localStorage.setItem(k, "1");
      window.localStorage.removeItem(k);
      return true;
    } catch (e) {
      return false;
    }
  })();
  var memoryStore = {}; // private mode / blocked storage fallback
  var encoder = new TextEncoder();
  var decoder = new TextDecoder("utf-8");

  function mem() {
    return new Uint8Array(wasm_memory.buffer);
  }
  function readStr(ptr, len) {
    // copy: decoding a view straight from wasm memory breaks on some engines
    return decoder.decode(mem().slice(ptr, ptr + len));
  }

  function pads() {
    var list = [];
    try {
      var raw = navigator.getGamepads ? navigator.getGamepads() : [];
      for (var i = 0; i < raw.length; i++) {
        var p = raw[i];
        if (p && p.connected !== false) list.push(p);
      }
    } catch (e) {}
    return list;
  }

  function isTouch() {
    try {
      if (window.matchMedia && window.matchMedia("(pointer: coarse)").matches) return true;
    } catch (e) {}
    return "ontouchstart" in window || (navigator.maxTouchPoints || 0) > 0;
  }

  function viewport() {
    var v = window.visualViewport;
    var w = v ? v.width : window.innerWidth;
    var h = v ? v.height : window.innerHeight;
    return [w, h];
  }

  function fullscreenElement() {
    return document.fullscreenElement || document.webkitFullscreenElement || null;
  }

  function register_plugin(importObject) {
    var env = importObject.env;

    env.ss_storage_set = function (kp, kl, vp, vl) {
      var k = "snow_siege:" + readStr(kp, kl);
      var v = readStr(vp, vl);
      if (storageOk) {
        try {
          window.localStorage.setItem(k, v);
          return;
        } catch (e) {}
      }
      memoryStore[k] = v;
    };

    env.ss_storage_get = function (kp, kl, buf, cap) {
      var k = "snow_siege:" + readStr(kp, kl);
      var v = null;
      if (storageOk) {
        try {
          v = window.localStorage.getItem(k);
        } catch (e) {}
      }
      if (v === null && Object.prototype.hasOwnProperty.call(memoryStore, k)) v = memoryStore[k];
      if (v === null) return -1;
      var bytes = encoder.encode(v);
      if (bytes.length > cap) return -1;
      mem().set(bytes, buf);
      return bytes.length;
    };

    env.ss_toggle_fullscreen = function () {
      try {
        if (fullscreenElement()) {
          (document.exitFullscreen || document.webkitExitFullscreen).call(document);
        } else {
          var el = document.documentElement;
          var req = el.requestFullscreen || el.webkitRequestFullscreen;
          if (req) {
            var r = req.call(el, { navigationUI: "hide" });
            if (r && r.catch) r.catch(function () {});
          }
          // try to keep landscape on phones (ignored where unsupported)
          if (screen.orientation && screen.orientation.lock) {
            screen.orientation.lock("landscape").catch(function () {});
          }
        }
      } catch (e) {}
    };

    env.ss_is_fullscreen = function () {
      return fullscreenElement() ? 1 : 0;
    };

    env.ss_page_visible = function () {
      return document.visibilityState === "hidden" ? 0 : 1;
    };

    env.ss_is_touch = function () {
      return isTouch() ? 1 : 0;
    };

    env.ss_gamepad_count = function () {
      return pads().length;
    };

    // standard mapping: bit i = buttons[i] (A B X Y LB RB LT RT Select Start
    // L3 R3 Up Down Left Right)
    env.ss_gamepad_buttons = function (i) {
      var p = pads()[i];
      if (!p) return 0;
      var bits = 0;
      for (var b = 0; b < Math.min(16, p.buttons.length); b++) {
        var btn = p.buttons[b];
        if (btn && (btn.pressed || btn.value > 0.5)) bits |= 1 << b;
      }
      return bits >>> 0;
    };

    env.ss_gamepad_axis = function (i, a) {
      var p = pads()[i];
      if (!p || a >= p.axes.length) return 0;
      var v = p.axes[a];
      return typeof v === "number" && isFinite(v) ? v : 0;
    };

    env.ss_css_min_side = function () {
      var v = viewport();
      return Math.min(v[0], v[1]);
    };

    env.ss_loading_done = function () {
      var el = document.getElementById("loading");
      if (el) {
        el.classList.add("done");
        setTimeout(function () {
          if (el.parentNode) el.parentNode.removeChild(el);
        }, 600);
      }
    };

    env.ss_context_lost = function () {
      return contextLost ? 1 : 0;
    };

    env.ss_vibrate = function (ms) {
      try {
        if (navigator.vibrate) navigator.vibrate(ms);
      } catch (e) {}
    };

    env.ss_now_ms = function () {
      return performance.now();
    };
  }

  function on_init() {
    var canvas = document.getElementById("glcanvas");
    if (canvas) {
      canvas.addEventListener("webglcontextlost", function (e) {
        e.preventDefault();
        contextLost = true;
        var el = document.getElementById("ctxlost");
        if (el) el.style.display = "flex";
      });
      canvas.focus();
    }
  }

  miniquad_add_plugin({
    register_plugin: register_plugin,
    on_init: on_init,
    name: "snow_siege",
    version: 1,
  });

  // --- page-level hygiene for a game on phones -------------------------------
  // no context menu, no pinch / double-tap zoom, no pull-to-refresh
  document.addEventListener("contextmenu", function (e) { e.preventDefault(); });
  document.addEventListener("gesturestart", function (e) { e.preventDefault(); });
  document.addEventListener("dblclick", function (e) { e.preventDefault(); }, { passive: false });
  document.addEventListener(
    "touchmove",
    function (e) {
      if (e.touches && e.touches.length > 1) e.preventDefault();
    },
    { passive: false }
  );
  // keys that would scroll / navigate the page belong to the game
  window.addEventListener(
    "keydown",
    function (e) {
      var k = e.key;
      if (k === " " || k === "Tab" || k === "Backspace" || k.indexOf("Arrow") === 0) e.preventDefault();
    },
    { passive: false }
  );
  // return focus to the canvas after any tap so keyboard keeps working
  window.addEventListener("pointerdown", function () {
    var c = document.getElementById("glcanvas");
    if (c && document.activeElement !== c) c.focus();
  });
})();
