// The Android app's terminal emulator page: xterm.js only (the website's TerminalView.tsx and output.ts), with no
// network. The app owns the WebSocket; it calls `window.lp` with output and controls, and this page answers through
// the one bridge object `LpTerm`: typed data, rendered bytes (flow control), the size it would fit, the cursor mode.
(function () {
  "use strict";
  var bridge = window.LpTerm;
  var config = JSON.parse(bridge.config());
  var light = { background: "#FFFFFF", foreground: "#17202B", cursor: "#16766C", cursorAccent: "#FFFFFF", selectionBackground: "#CDE9E4", black: "#17202B", brightBlack: "#637184", red: "#B42318", brightRed: "#B42318", green: "#1A7F37", brightGreen: "#1A7F37", yellow: "#8A5D00", brightYellow: "#8A5D00", blue: "#1F63B0", brightBlue: "#1F63B0", magenta: "#8250DF", brightMagenta: "#8250DF", cyan: "#0D7266", brightCyan: "#0D7266", white: "#4B5767", brightWhite: "#17202B" };
  var dark = { background: "#0D1117", foreground: "#E6EDF3", cursor: "#79D7C6", cursorAccent: "#0D1117", selectionBackground: "#23364D", black: "#484F58", brightBlack: "#98A6B7", red: "#FF939A", brightRed: "#FFA8AD", green: "#70D68B", brightGreen: "#8DE5A2", yellow: "#EAC76A", brightYellow: "#F4DB91", blue: "#83BAFF", brightBlue: "#A5CEFF", magenta: "#C3A0FF", brightMagenta: "#D5BAFF", cyan: "#79D7C6", brightCyan: "#9BE6D9", white: "#B6C2CF", brightWhite: "#E6EDF3" };
  var theme = config.dark ? dark : light;
  document.body.style.background = theme.background;
  var scroll = document.getElementById("scroll");
  var host = document.getElementById("host");
  var t = new Terminal({ theme: theme, fontFamily: '"DejaVu Sans Mono", "Droid Sans Mono", "Roboto Mono", monospace', fontSize: config.fontSize || 12, scrollback: 5000, allowProposedApi: false });
  var fit = new FitAddon.FitAddon();
  t.loadAddon(fit);
  t.open(host);

  // `owner`: who decides the PTY size (self, other, none); `pty`: that size. `conn` numbers the app's connection
  // and `epoch` the daemon's output window, so a late acknowledgement never credits a newer stream.
  var owner = "self";
  var pty = { rows: t.rows, cols: t.cols };
  var replaying = false;
  var conn = 0;
  var epoch = 0;
  var appCursor = false;

  function report() {
    if (replaying) return;
    var d = fit.proposeDimensions();
    if (!d || !isFinite(d.rows) || !isFinite(d.cols)) return;
    bridge.fitted(d.rows, d.cols);
  }

  // Owner: fit the page. Others: the PTY size, scrollable.
  function refit() {
    if (replaying || !scroll.clientWidth || !scroll.clientHeight) return;
    var letterbox = owner !== "self";
    scroll.className = letterbox ? "letterbox" : "";
    if (t.element) t.element.style.width = t.element.style.height = letterbox ? "max-content" : "";
    if (!letterbox) fit.fit();
    else if (t.rows !== pty.rows || t.cols !== pty.cols) t.resize(pty.cols, pty.rows);
    report();
  }

  function mode() {
    var m = !!t.modes.applicationCursorKeysMode;
    if (m !== appCursor) { appCursor = m; bridge.mode(m); }
  }

  function take(o, rows, cols) { owner = o; pty = { rows: rows, cols: cols }; }

  window.lp = {
    // A fresh snapshot follows: CAN cancels an unfinished escape sequence, RIS resets parser, modes and screens.
    reset: function (c, e, rows, cols, o) {
      conn = c; epoch = e; replaying = true; take(o, rows, cols);
      t.write(new Uint8Array([0x18, 0x1b, 0x63]), function () { t.resize(cols, rows); });
    },
    // The previous stream continues: no reset, the missing bytes follow at the PTY size.
    resume: function (c, e, rows, cols, o) {
      conn = c; epoch = e; replaying = true; take(o, rows, cols);
      t.write("", function () { t.resize(cols, rows); });
    },
    data: function (b64) {
      var bin = atob(b64);
      var n = bin.length;
      var bytes = new Uint8Array(n);
      for (var i = 0; i < n; i++) bytes[i] = bin.charCodeAt(i);
      var c = conn, e = epoch;
      t.write(bytes, function () { bridge.rendered(c, e, n); mode(); });
    },
    ready: function () {
      var c = conn, e = epoch;
      t.write("", function () {
        if (c !== conn || e !== epoch) return;
        replaying = false;
        refit();
      });
    },
    // After the output written at the previous size.
    size: function (rows, cols, o) {
      var c = conn;
      t.write("", function () { if (c === conn) { take(o, rows, cols); refit(); } });
    },
    input: function (s) { t.input(s, true); },
    paste: function (s) { t.paste(s); },
    focus: function () { t.focus(); },
    blur: function () { t.blur(); },
    selectAll: function () { t.selectAll(); },
    selection: function () { return t.getSelection(); },
  };

  t.onData(function (d) { bridge.input(d); });
  t.onBinary(function (d) { bridge.binary(d); });
  new ResizeObserver(refit).observe(scroll);
  refit();
  bridge.loaded();
})();
