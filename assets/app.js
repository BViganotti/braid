/* Braid Studio UI. No frameworks, no external assets. */
(() => {
  "use strict";

  const $ = (selector) => document.querySelector(selector);
  const state = {
    token: "",
    examples: [],
    report: null,
    analyzedInput: "",
    analyzedGrammar: "",
    incrementalPrevious: null,
    incrementalTimer: 0,
    analyzing: false,
    eventSource: null,
    logCount: 0,
  };

  function el(tag, props, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (value === undefined || value === null || value === false) continue;
      if (key === "class") node.className = value;
      else if (key === "text") node.textContent = value;
      else if (key === "dataset") Object.assign(node.dataset, value);
      else if (key.startsWith("on") && typeof value === "function") {
        node.addEventListener(key.slice(2).toLowerCase(), value);
      } else if (value === true) node.setAttribute(key, "");
      else node.setAttribute(key, String(value));
    }
    for (const child of children.flat(4)) {
      if (child === undefined || child === null || child === false) continue;
      node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  function badge(text, kind) {
    return el("span", { class: `badge ${kind || ""}`, text });
  }

  function chip(text, kind) {
    const node = $("#status-chip");
    node.textContent = text;
    node.className = `chip ${kind || "idle"}`;
  }

  function card(title, body, kind) {
    return el(
      "section",
      { class: `card ${kind || ""}` },
      title ? el("h3", { text: title }) : null,
      body
    );
  }

  function callout(text, kind) {
    return el("div", { class: `callout ${kind || ""}`, text });
  }

  function stat(label, value, tone) {
    return el(
      "div",
      { class: "stat" },
      el("div", { class: "label", text: label }),
      el("div", { class: `value ${tone || ""}`, text: String(value) })
    );
  }

  function statsGrid(items) {
    return el("div", { class: "stat-grid" }, items.map(([label, value, tone]) => stat(label, value, tone)));
  }

  function kv(items) {
    const dl = el("dl", { class: "kv" });
    for (const [key, value] of items) {
      dl.append(el("dt", { text: key }), el("dd", {}, value instanceof Node ? value : String(value)));
    }
    return dl;
  }

  function table(headers, rows) {
    const thead = el("thead", {}, el("tr", {}, headers.map((h) => el("th", { text: h }))));
    const tbody = el("tbody");
    for (const row of rows) {
      const tr = el("tr");
      for (const cell of row) {
        tr.append(el("td", {}, cell instanceof Node ? cell : String(cell)));
      }
      tbody.append(tr);
    }
    return el("div", { class: "table-wrap" }, el("table", {}, thead, tbody));
  }

  function spanText(span) {
    if (!span) return "—";
    return `${span.start}..${span.end}`;
  }

  const byteEncoder = new TextEncoder();

  function lineCol(source, offset) {
    if (typeof source !== "string" || typeof offset !== "number") return "";
    // Spans are UTF-8 byte offsets, not JavaScript UTF-16 indices. Walk the
    // encoded bytes and count Unicode scalar values for the column.
    const bytes = byteEncoder.encode(source);
    const limit = Math.min(offset, bytes.length);
    let line = 1;
    let col = 1;
    let i = 0;
    while (i < limit) {
      const byte = bytes[i];
      if (byte === 0x0a) {
        line += 1;
        col = 1;
        i += 1;
        continue;
      }
      let width = 1;
      if (byte >= 0xf0) width = 4;
      else if (byte >= 0xe0) width = 3;
      else if (byte >= 0xc0) width = 2;
      if (i + width > limit) break;
      i += width;
      col += 1;
    }
    return `${line}:${col}`;
  }

  function fmtMs(value) {
    if (typeof value !== "number" || !Number.isFinite(value)) return "—";
    if (value < 1) return `${value.toFixed(3)} ms`;
    if (value < 100) return `${value.toFixed(2)} ms`;
    return `${value.toFixed(1)} ms`;
  }

  function severityKind(severity) {
    if (severity === "error") return "bad";
    if (severity === "warning") return "warn";
    return "info";
  }

  function diagList(diagnostics, source) {
    if (!diagnostics || diagnostics.length === 0) return null;
    return el(
      "div",
      { class: "stack" },
      diagnostics.map((d) => {
        const where = d.span ? ` · ${lineCol(source, d.span.start)} (${spanText(d.span)})` : "";
        return el(
          "div",
          { class: `diag ${d.severity || "info"}` },
          el(
            "div",
            { class: "diag-head" },
            badge(d.severity || "info", severityKind(d.severity)),
            el("span", { class: "diag-code", text: d.code || "" }),
            el("span", { class: "diag-msg", text: d.message || "" }),
            where ? el("span", { class: "span", text: where }) : null
          ),
          d.hint ? el("div", { class: "diag-hint", text: d.hint }) : null
        );
      })
    );
  }

  function expectedLine(error) {
    if (!error) return "";
    const failure = error.failure || error;
    const names = failure.expected_names ||
      (failure.expected ? failure.expected.map((e) => e.name || e) : []);
    if (names && names.length) return `Expected one of: ${names.slice(0, 24).join(", ")}`;
    return error.message || "";
  }

  function log(message, kind) {
    const box = $("#log");
    const now = new Date();
    const stamp = now.toLocaleTimeString([], { hour12: false });
    const line = el(
      "div",
      { class: "log-line" },
      el("span", { class: "time", text: `[${stamp}] ` }),
      el("span", { class: kind || "", text: message })
    );
    box.append(line);
    state.logCount += 1;
    while (box.childElementCount > 240) box.firstElementChild.remove();
    box.scrollTop = box.scrollHeight;
  }

  class ApiError extends Error {
    constructor(status, message) {
      super(message);
      this.status = status;
    }
  }

  async function api(path, options) {
    const opts = Object.assign({}, options || {});
    const headers = Object.assign({ "X-Braid-Token": state.token }, opts.headers || {});
    if (opts.body && !headers["Content-Type"]) headers["Content-Type"] = "application/json";
    opts.headers = headers;
    const response = await fetch(path, opts);
    const text = await response.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch (_) {
      json = null;
    }
    if (!response.ok) {
      const message = json && json.error ? json.error : text || `HTTP ${response.status}`;
      throw new ApiError(response.status, message);
    }
    if (json === null) throw new ApiError(response.status, "response was not JSON");
    return json;
  }

  function setStatus(report) {
    if (!report || !report.ok) {
      chip("rejected", "bad");
      return;
    }
    const earley = report.earley && report.earley.accepted;
    const lalr = report.lalr && report.lalr.parse && report.lalr.parse.accepted;
    if (!earley) {
      chip(report.recovery && report.recovery.recovered ? "recovered" : "parse failed", "warn");
    } else if (!lalr) {
      chip("LALR blocked", "warn");
    } else {
      chip("accepted", "ok");
    }
  }

  function setMeta() {
    const grammar = $("#grammar").value;
    const input = $("#input").value;
    $("#grammar-meta").textContent = `${grammar.length} bytes · ${grammar.split("\n").length} lines`;
    $("#input-meta").textContent = `${input.length} bytes · ${input.split("\n").length} lines`;
  }

  function setupTabs() {
    const tabs = Array.from(document.querySelectorAll(".tab"));
    for (const tab of tabs) {
      tab.addEventListener("click", () => {
        for (const other of tabs) {
          other.classList.toggle("active", other === tab);
          other.setAttribute("aria-selected", other === tab ? "true" : "false");
        }
        for (const panel of document.querySelectorAll(".panel")) {
          panel.classList.toggle("active", panel.id === `panel-${tab.dataset.tab}`);
        }
      });
    }
  }

  function showTab(name) {
    const tab = document.querySelector(`.tab[data-tab="${name}"]`);
    if (tab) tab.click();
  }

  function connectEvents() {
    if (!state.token || typeof EventSource === "undefined") {
      $("#sse-state").textContent = "SSE unavailable";
      return;
    }
    if (state.eventSource) state.eventSource.close();
    const source = new EventSource(`/api/events?token=${encodeURIComponent(state.token)}`);
    state.eventSource = source;
    source.addEventListener("hello", () => {
      $("#sse-state").textContent = "connected";
      $("#sse-state").className = "muted ok";
    });
    source.addEventListener("log", (event) => {
      try {
        const data = JSON.parse(event.data);
        const summary = data.summary || data;
        const parts = [];
        if (summary.earley_accepted) parts.push("earley ok");
        else parts.push("earley rejected");
        if (summary.lalr_clean) parts.push("lalr clean");
        else if (summary.lalr_built) parts.push("lalr conflicted");
        if (summary.ambiguous) parts.push("ambiguous");
        if (summary.recovered) parts.push("recovered");
        log(
          `analysis: ${parts.join(" · ")} · ${summary.tokens} tokens · ${fmtMs(summary.total_ms)}`,
          summary.earley_accepted ? "ok" : "warn"
        );
      } catch (_) {
        log("analysis event received", "");
      }
    });
    source.addEventListener("shutdown", () => {
      $("#sse-state").textContent = "server stopped";
      source.close();
    });
    source.onerror = () => {
      $("#sse-state").textContent = "reconnecting…";
      $("#sse-state").className = "muted warn";
    };
  }

  async function loadExamples() {
    try {
      const data = await api("/api/examples");
      state.examples = data.examples || [];
      const select = $("#example-select");
      clear(select);
      for (const example of state.examples) {
        select.append(el("option", { value: example.id, text: example.title }));
      }
      if (state.examples.length) {
        select.value = state.examples[0].id;
        applyExample(state.examples[0]);
        log(`loaded ${state.examples.length} embedded examples`, "ok");
        await analyzeNow();
      }
    } catch (error) {
      log(`examples failed: ${error.message}`, "bad");
      chip("no token", "bad");
    }
  }

  function applyExample(example) {
    $("#grammar").value = example.grammar;
    $("#input").value = example.input;
    state.incrementalPrevious = example.input;
    setMeta();
    clear($("#incremental-content"));
    $("#incremental-content").append(
      callout("Analyze to establish a token baseline, then edit the input to compare incremental tokenization with a full scan.", "info")
    );
  }

  function downloadJson(filename, value) {
    const blob = new Blob([JSON.stringify(value, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const anchor = el("a", { href: url, download: filename });
    document.body.append(anchor);
    anchor.click();
    anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function exportReport() {
    if (!state.report) return;
    downloadJson("braid-analysis.json", state.report);
    log("exported the last analysis report", "ok");
  }

  function exportAst() {
    if (!state.report || !state.report.ast || !state.report.ast.available) return;
    downloadJson("braid-ast.json", state.report.ast.tree);
    log("exported the AST JSON", "ok");
  }

  async function analyzeNow() {
    if (state.analyzing) return;
    if (!state.token) {
      chip("no token", "bad");
      return;
    }
    state.analyzing = true;
    $("#analyze").disabled = true;
    chip("analyzing…", "busy");
    const grammar = $("#grammar").value;
    const input = $("#input").value;
    try {
      const report = await api("/api/analyze", {
        method: "POST",
        body: JSON.stringify({ grammar, input, include_recovery: true }),
      });
      state.report = report;
      $("#export-report").disabled = false;
      state.analyzedInput = input;
      state.analyzedGrammar = grammar;
      state.incrementalPrevious = input;
      renderAll(report);
      setStatus(report);
      if ($("#input").value !== state.analyzedInput) scheduleIncremental();
      const summary = report.summary || {};
      log(
        `analysis · ${summary.tokens || 0} tokens · earley ${summary.earley_accepted ? "ok" : "rejected"} · lalr ${summary.lalr_clean ? "clean" : "conflicted"} · ${fmtMs(summary.total_ms)}`,
        summary.earley_accepted ? "ok" : "warn"
      );
    } catch (error) {
      state.report = null;
      $("#export-report").disabled = true;
      chip("error", "bad");
      log(`analysis failed: ${error.message}`, "bad");
      renderFatal(error);
    } finally {
      state.analyzing = false;
      $("#analyze").disabled = false;
    }
  }

  function renderFatal(error) {
    const body = el(
      "div",
      { class: "stack" },
      callout(`Analysis failed: ${error.message}`, "bad"),
      callout("The Studio talks only to the local Braid server. Check that the server is still running and that the URL contains the capability token.", "info")
    );
    for (const id of ["overview-content", "tokens-content", "tree-content", "ast-content", "items-content", "conflicts-content", "ambiguity-content", "recovery-content", "diagnostics-content"]) {
      const node = $(`#${id}`);
      if (node) {
        clear(node);
        node.append(body.cloneNode(true));
        node.classList.remove("hidden");
      }
    }
    $("#overview-empty").classList.add("hidden");
  }

  function renderAll(report) {
    renderOverview(report);
    renderTokens(report);
    renderTree(report);
    renderAst(report);
    renderItems(report);
    renderConflicts(report);
    renderAmbiguity(report);
    renderRecovery(report);
    renderDiagnostics(report);
  }

  function renderOverview(report) {
    const box = $("#overview-content");
    const empty = $("#overview-empty");
    clear(box);
    empty.classList.add("hidden");
    if (!report || !report.grammar) {
      empty.classList.remove("hidden");
      return;
    }
    const g = report.grammar;
    const earley = report.earley || {};
    const lalr = report.lalr || {};
    const ast = report.ast || {};
    const summary = report.summary || {};
    const stack = el("div", { class: "stack" });

    stack.append(
      card(
        `${g.name} · ${g.start_name}`,
        el(
          "div",
          { class: "stack" },
          el("p", { class: "muted", text: g.summary }),
          statsGrid([
            ["nonterminals", g.nonterminal_count],
            ["terminals", g.terminal_count],
            ["productions", g.production_count],
            ["precedence", g.max_precedence],
            ["tokens", summary.tokens || 0],
            ["AST nodes", ast.node_count || 0],
          ]),
          diagList(g.diagnostics || [], $("#grammar").value)
        ),
        "card-accent"
      )
    );

    const statusItems = [
      ["Earley", earley.accepted ? "accepted" : "rejected", earley.accepted ? "ok" : "bad"],
      ["LALR table", lalr.built ? (lalr.clean ? "clean" : "conflicted") : "not built", lalr.built ? (lalr.clean ? "ok" : "warn") : "bad"],
      ["LALR parse", lalr.parse && lalr.parse.accepted ? "accepted" : "rejected", lalr.parse && lalr.parse.accepted ? "ok" : "warn"],
      ["Ambiguity", summary.ambiguous ? "witness available" : "none", summary.ambiguous ? "warn" : "ok"],
      ["Recovery", summary.recovered ? "repaired" : "not needed", summary.recovered ? "warn" : "ok"],
      ["Total", fmtMs(summary.total_ms), ""],
    ];
    stack.append(
      card(
        "Pipeline",
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "stat-grid" },
            statusItems.map(([label, value, tone]) => stat(label, value, tone))
          ),
          el(
            "div",
            { class: "row" },
            badge("Earley chart", "info"),
            badge("LR(1) → LALR merge", "purple"),
            badge("sandboxed actions", "ok"),
            badge("bounded forest", "warn")
          )
        )
      )
    );

    if (!report.ok) {
      stack.append(callout("The grammar or input has errors. Fix diagnostics before trusting parse results.", "bad"));
    }
    if (summary.ambiguous) {
      stack.append(
        callout(
          "Earley found more than one derivation. That is real grammar ambiguity; LALR precedence may still pick one tree, but it does not remove the ambiguity.",
          "info"
        )
      );
    }
    if (lalr.built && !lalr.clean) {
      stack.append(
        callout(
          `${lalr.unresolved_conflicts} unresolved LALR conflict(s). The LALR parser refuses conflicted cells instead of guessing.`,
          "bad"
        )
      );
    }
    if (report.recovery && report.recovery.recovered) {
      stack.append(callout(`Earley failed, but recovery found a complete parse with ${report.recovery.edits.length} edit(s).`, "info"));
    }

    const timingRows = report.timings
      ? Object.entries(report.timings)
          .filter(([key]) => key.endsWith("_ms"))
          .map(([key, value]) => [key.replace("_ms", ""), fmtMs(value)])
      : [];
    stack.append(
      card(
        "Timings",
        el(
          "div",
          { class: "stack" },
          kv(timingRows.map(([key, value]) => [key, value])),
          el("p", { class: "span", text: "Measured on this machine for this request. Not a benchmark." })
        )
      )
    );

    const productions = (g.productions || []).map((p) =>
      el(
        "div",
        { class: "card" },
        el("div", { class: "row" }, el("code", { class: "mono", text: p.display || "" })),
        el(
          "div",
          { class: "row" },
          badge(`p${p.id}`, "info"),
          p.precedence ? badge(`${p.precedence.assoc} ${p.precedence.level}`, "purple") : badge("no precedence", ""),
          p.action ? badge("action", "ok") : null
        ),
        el("div", { class: "span", text: spanText(p.span) })
      )
    );
    stack.append(card(`Productions (${productions.length})`, el("div", { class: "stack" }, productions)));

    const terminals = (g.terminals || []).map((t) => [
      String(t.index),
      el("span", { class: "tok-terminal", text: t.name }),
      el("code", { class: "mono", text: t.display }),
      t.ignored ? badge("ignored", "warn") : badge("token", "ok"),
      t.precedence ? `${t.precedence.assoc} ${t.precedence.level}` : "—",
    ]);
    stack.append(card("Terminals", table(["#", "name", "pattern", "kind", "precedence"], terminals)));

    box.append(stack);
  }

  function renderTokens(report) {
    const box = $("#tokens-content");
    clear(box);
    const input = report.input;
    if (!input) {
      box.append(el("div", { class: "empty", text: "No token data." }));
      return;
    }
    const stack = el("div", { class: "stack" });
    stack.append(
      statsGrid([
        ["tokens", input.token_count],
        ["bytes", input.bytes],
        ["lex errors", (input.errors || []).length, (input.errors || []).length ? "bad" : "ok"],
        ["truncated", input.truncated ? "yes" : "no", input.truncated ? "bad" : "ok"],
      ])
    );
    if (input.errors && input.errors.length) {
      stack.append(card("Lexical errors", diagList(input.errors, $("#input").value), "card-bad"));
    }
    const rows = (input.tokens || []).map((token) => [
      String(token.index),
      el("span", { class: "tok-terminal", text: token.name }),
      el("code", { class: "mono tok-text", text: JSON.stringify(token.text) }),
      el("span", { class: "span", text: spanText(token.span) }),
      token.synthetic ? badge("synthetic", "warn") : "",
    ]);
    stack.append(card(`Token stream (${rows.length})`, table(["#", "terminal", "text", "span", "flag"], rows)));
    box.append(stack);
  }

  function treeNode(tree, grammar, tokens, depth) {
    if (!tree) return el("div", { class: "tree-empty", text: "missing" });
    if (tree.kind === "token") {
      return el(
        "div",
        { class: "tree-line" },
        el("span", { class: "tree-token", text: tree.terminal_name || "token" }),
        el("span", { class: "tree-token-text", text: JSON.stringify(tree.text || "") }),
        el("span", { class: "span", text: spanText(tree.span) })
      );
    }
    const children = (tree.children || []).map((child) => treeNode(child, grammar, tokens, depth + 1));
    const line = el(
      "div",
      { class: "tree-line" },
      el("span", { class: "tree-kind", text: tree.rule_name || "branch" }),
      badge(`p${tree.production}`, "info"),
      el("span", { class: "tree-rule", text: tree.production_text || "" }),
      el("span", { class: "span", text: spanText(tree.span) })
    );
    if (children.length === 0) {
      return el("div", { class: "tree-branch" }, line, el("div", { class: "tree-empty", text: "ε" }));
    }
    if (depth >= 24) {
      return el(
        "details",
        { class: "tree-branch" },
        el("summary", {}, line),
        el("div", {}, children)
      );
    }
    return el("div", { class: "tree-branch" }, line, el("div", {}, children));
  }

  function renderTree(report) {
    const box = $("#tree-content");
    clear(box);
    const stack = el("div", { class: "stack" });
    const earley = report.earley || {};
    if (!earley.accepted) {
      const error = earley.error || {};
      stack.append(
        card(
          "Earley parse failed",
          el(
            "div",
            { class: "stack" },
            el("p", { text: error.message || "No parse." }),
            el("p", { class: "span", text: expectedLine(error) }),
            error.failure ? kv([
              ["furthest token", error.failure.furthest],
              ["at end", error.failure.at_end ? "yes" : "no"],
              ["expected", (error.failure.expected_names || []).join(", ") || "—"],
            ]) : null
          ),
          "card-bad"
        )
      );
    } else {
      const stats = earley.stats || {};
      stack.append(
        card(
          "Earley · first derivation",
          el(
            "div",
            { class: "stack" },
            el(
              "div",
              { class: "row" },
              badge("accepted", "ok"),
              badge(`${stats.states} states`, "info"),
              badge(`${stats.sets} sets`, ""),
              badge(`${stats.derivations} derivations`, "purple"),
              (earley.ambiguity && earley.ambiguity.ambiguous) ? badge("ambiguous", "warn") : badge("unambiguous", "ok")
            ),
            statsGrid([
              ["chart states", stats.states || 0],
              ["sets", stats.sets || 0],
              ["max set", stats.max_set_states || 0],
              ["derivations", stats.derivations || 0],
              ["spans", stats.completion_spans || 0],
              ["ambiguous nodes", stats.ambiguous_nodes || 0, stats.ambiguous_nodes ? "warn" : "ok"],
            ]),
            treeNode(earley.tree, report.grammar, (report.input || {}).tokens, 0)
          ),
          "card-accent"
        )
      );
    }

    const lalr = report.lalr || {};
    if (lalr.built) {
      if (lalr.parse && lalr.parse.accepted) {
        stack.append(
          card(
            "LALR parse tree",
            el(
              "div",
              { class: "stack" },
              el(
                "div",
                { class: "row" },
                badge("accepted", "ok"),
                badge(`${lalr.parse.steps} steps`, ""),
                badge(`${lalr.parse.shifts} shifts`, ""),
                badge(`${lalr.parse.reductions} reductions`, ""),
                lalr.clean ? badge("clean table", "ok") : badge("conflicted table", "warn")
              ),
              treeNode(lalr.parse.tree, report.grammar, (report.input || {}).tokens, 0)
            )
          )
        );
      } else {
        const error = (lalr.parse && lalr.parse.error) || {};
        stack.append(
          card(
            "LALR parse rejected",
            el(
              "div",
              { class: "stack" },
              el("p", { text: error.message || (lalr.error && lalr.error.message) || "No LALR parse." }),
              error.terminal_name ? kv([
                ["token", error.token_index],
                ["terminal", error.terminal_name],
                ["state", error.state],
                ["at end", error.at_end ? "yes" : "no"],
              ]) : null
            ),
            "card-warn"
          )
        );
      }
    } else if (lalr.error) {
      stack.append(card("LALR table unavailable", el("p", { text: lalr.error.message || "table build failed" }), "card-bad"));
    }
    box.append(stack);
  }

  function astNode(value) {
    if (!value) return el("div", { class: "tree-empty", text: "missing" });
    if (value.kind === "text") {
      return el(
        "div",
        { class: "tree-line" },
        el("span", { class: "tree-token", text: value.terminal || "token" }),
        el("span", { class: "tree-token-text", text: JSON.stringify(value.text || "") }),
        el("span", { class: "span", text: spanTextFromArray(value.span) })
      );
    }
    if (value.kind === "string") {
      return el("div", { class: "tree-line" }, badge("synthetic", "purple"), el("span", { text: JSON.stringify(value.value || "") }));
    }
    if (value.kind === "list") {
      return el(
        "div",
        { class: "tree-branch" },
        el("div", { class: "tree-line" }, el("span", { class: "tree-kind", text: "list" }), el("span", { class: "span", text: spanTextFromArray(value.span) })),
        el("div", {}, (value.children || []).map(astNode))
      );
    }
    const line = el(
      "div",
      { class: "tree-line" },
      el("span", { class: "tree-kind", text: value.kind || "node" }),
      badge(`p${value.production}`, "info"),
      el("span", { class: "tree-rule", text: value.rule || "" }),
      el("span", { class: "span", text: spanTextFromArray(value.span) })
    );
    return el(
      "div",
      { class: "tree-branch" },
      line,
      el("div", {}, (value.children || []).map(astNode))
    );
  }

  function spanTextFromArray(span) {
    if (!span || span.length !== 2) return "—";
    return `${span[0]}..${span[1]}`;
  }

  function renderAst(report) {
    const box = $("#ast-content");
    clear(box);
    const ast = report.ast || {};
    const stack = el("div", { class: "stack" });
    if (!ast.available) {
      stack.append(card("AST unavailable", el("p", { text: ast.error || "No AST." }), "card-bad"));
      box.append(stack);
      return;
    }
    stack.append(
      card(
        "AST",
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            badge(ast.strategy || "action evaluation", "purple"),
            ast.round_trip ? badge("token round-trip", "ok") : badge("tokens dropped by actions", "warn"),
            badge(`${ast.node_count} nodes`, "info"),
            badge(`depth ${ast.depth}`, ""),
            badge(`${ast.leaf_count} leaves`, "")
          ),
          statsGrid([
            ["nodes", ast.node_count || 0],
            ["depth", ast.depth || 0],
            ["leaves", ast.leaf_count || 0],
            ["round-trip", ast.round_trip ? "yes" : "no", ast.round_trip ? "ok" : "warn"],
          ]),
          astNode(ast.tree),
          el(
            "div",
            { class: "row" },
            el(
              "button",
              { id: "download-ast", class: "ghost small", onclick: exportAst },
              "Download AST JSON"
            )
          ),
          el(
            "details",
            {},
            el("summary", { text: "Raw AST JSON" }),
            el("pre", { text: JSON.stringify(ast.tree, null, 2) })
          ),
          el("p", { class: "span", text: `Reconstructed significant text: ${JSON.stringify(ast.reconstructed || "")}` })
        ),
        "card-accent"
      )
    );
    box.append(stack);
  }

  function renderItems(report) {
    const box = $("#items-content");
    clear(box);
    const lalr = report.lalr || {};
    const stack = el("div", { class: "stack" });
    if (!lalr.built) {
      stack.append(card("LALR table unavailable", el("p", { text: (lalr.error && lalr.error.message) || "table build failed" }), "card-bad"));
      box.append(stack);
      return;
    }
    const stats = lalr.stats || {};
    stack.append(
      card(
        "LALR(1) automaton",
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            lalr.clean ? badge("clean", "ok") : badge(`${lalr.unresolved_conflicts} unresolved`, "bad"),
            badge(`${stats.canonical_states} canonical LR(1)`, "purple"),
            badge(`${stats.states} merged LALR`, "info"),
            badge(`${stats.conflicts} conflicts`, stats.conflicts ? "warn" : "ok")
          ),
          statsGrid([
            ["canonical states", stats.canonical_states || 0],
            ["LALR states", stats.states || 0],
            ["items", stats.items || 0],
            ["transitions", stats.transitions || 0],
            ["cells", stats.cells || 0],
            ["conflicts", stats.conflicts || 0],
          ]),
          el("p", { class: "span", text: "Canonical LR(1) states are merged by LR(0) kernel. Items show their lookahead after the comma." })
        ),
        "card-accent"
      )
    );

    const allStates = lalr.states || [];
    const container = el("div", { class: "stack" });
    const limit = 80;
    let shown = 0;
    function addStates(count) {
      const end = Math.min(shown + count, allStates.length);
      for (let i = shown; i < end; i += 1) {
        const s = allStates[i];
        const body = el(
          "div",
          { class: "state-body" },
          el(
            "div",
            {},
            el("div", { class: "state-label", text: "Kernel" }),
            el("ul", {}, (s.kernel || []).map((item) => el("li", { text: item })))
          ),
          el(
            "div",
            {},
            el("div", { class: "state-label", text: "Transitions" }),
            el("ul", {}, (s.transitions || []).map((item) => el("li", { text: item })))
          ),
          el(
            "div",
            { class: "state-actions" },
            el("div", { class: "state-label", text: "Items" }),
            el("ul", {}, (s.items || []).map((item) => el("li", { text: item })))
          ),
          el(
            "div",
            { class: "state-actions" },
            el("div", { class: "state-label", text: "Actions" }),
            el("ul", {}, (s.actions || []).map((item) => el("li", { text: item })))
          )
        );
        container.append(
          el(
            "details",
            { class: "state-card", open: i < 4 },
            el(
              "summary",
              {},
              el("span", { text: `State ${s.id}` }),
              el("span", { class: "span", text: `${(s.items || []).length} items · ${(s.transitions || []).length} transitions` })
            ),
            body
          )
        );
      }
      shown = end;
    }
    addStates(limit);
    stack.append(card(`States (${allStates.length})`, container));
    if (allStates.length > shown) {
      const more = el("button", { class: "ghost", text: `Show ${Math.min(limit, allStates.length - shown)} more states` });
      more.addEventListener("click", () => {
        addStates(limit);
        if (shown >= allStates.length) more.remove();
        else more.textContent = `Show ${Math.min(limit, allStates.length - shown)} more states`;
      });
      stack.append(more);
    }
    if (lalr.states_truncated) {
      stack.append(callout("The server truncated exported states. The table itself was built in full; this is an export limit for the browser.", "info"));
    }
    box.append(stack);
  }

  function renderConflicts(report) {
    const box = $("#conflicts-content");
    clear(box);
    const lalr = report.lalr || {};
    const stack = el("div", { class: "stack" });
    if (!lalr.built) {
      stack.append(card("No table", el("p", { text: (lalr.error && lalr.error.message) || "LALR table was not built." }), "card-bad"));
      box.append(stack);
      return;
    }
    const conflicts = lalr.conflicts || [];
    if (conflicts.length === 0) {
      stack.append(card("No conflicts", el("p", { class: "muted", text: "Every populated ACTION cell has exactly one action. The LALR parser can run this grammar deterministically." }), "card-accent"));
    } else {
      stack.append(
        card(
          `${conflicts.length} conflict${conflicts.length === 1 ? "" : "s"}`,
          el(
            "div",
            { class: "stack" },
            el(
              "div",
              { class: "row" },
              badge(`${lalr.unresolved_conflicts} unresolved`, lalr.unresolved_conflicts ? "bad" : "ok"),
              badge("resolved conflicts stay visible", "info")
            ),
            el("p", { class: "muted", text: "Precedence-resolved cells are not hidden. The parser refuses only unresolved cells." })
          ),
          "card-accent"
        )
      );
      for (const conflict of conflicts) {
        const isBad = conflict.unresolved;
        const body = el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            badge(conflict.kind || "conflict", isBad ? "bad" : "warn"),
            badge(`state ${conflict.state}`, "info"),
            el("code", { class: "mono", text: conflict.terminal_name || "" }),
            badge(conflict.resolution || "resolution", isBad ? "bad" : "ok")
          ),
          el("p", { class: "muted", text: conflict.summary || "" }),
          el("p", { class: "span", text: conflict.explanation || "" }),
          el(
            "div",
            { class: "row" },
            ...(conflict.actions || []).map((action) => badge(action, "purple")),
            conflict.resolved ? badge(`chosen: ${conflict.resolved}`, "ok") : badge("no winner", "bad")
          )
        );
        stack.append(el("section", { class: `card ${isBad ? "card-bad" : "card-warn"}` }, body));
      }
    }
    if (lalr.conflicts_truncated) {
      stack.append(callout("Conflict list truncated for export. The full conflict count is in the table statistics.", "info"));
    }
    box.append(stack);
  }

  function renderAmbiguity(report) {
    const box = $("#ambiguity-content");
    clear(box);
    const earley = report.earley || {};
    const ambiguity = earley.ambiguity || {};
    const stack = el("div", { class: "stack" });
    if (!earley.accepted) {
      stack.append(card("No parse", el("p", { text: "Ambiguity requires an accepted parse. Recovery has its own view." }), "card-warn"));
      box.append(stack);
      return;
    }
    if (!ambiguity.ambiguous) {
      stack.append(
        card(
          "No ambiguity found",
          el(
            "div",
            { class: "stack" },
            el("p", { class: "muted", text: "Every completed span in the Earley forest has one derivation before the configured cap." }),
            ambiguity.truncated ? callout("However, the forest was truncated by a cycle or resource cap, so this is not a completeness proof.", "bad") : null
          ),
          "card-accent"
        )
      );
      box.append(stack);
      return;
    }
    stack.append(
      card(
        `Ambiguity · ${ambiguity.ambiguous_nodes} node${ambiguity.ambiguous_nodes === 1 ? "" : "s"}`,
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            badge("witness pair", "warn"),
            ambiguity.truncated ? badge("forest truncated", "bad") : badge("within limits", "ok")
          ),
          el("p", { class: "muted", text: "Both trees below parse the same token stream. They are concrete derivations from the forest, not synthesized examples." })
        ),
        "card-warn"
      )
    );
    const witness = ambiguity.witness;
    if (!witness) {
      stack.append(callout(ambiguity.note || "Ambiguity was detected but no witness could be materialized within limits.", "bad"));
    } else {
      const meta = kv([
        ["nonterminal", witness.nonterminal_name || witness.nonterminal],
        ["span", spanText(witness.span)],
        ["productions", `${witness.first_production} vs ${witness.second_production}`],
        ["scope", witness.full ? "full start-symbol parses" : "ambiguous subtree only"],
      ]);
      const grid = el(
        "div",
        { class: "witness-grid" },
        el("div", { class: "witness" }, el("h4", { text: "Derivation A" }), treeNode(witness.first, report.grammar, (report.input || {}).tokens, 0)),
        el("div", { class: "witness" }, el("h4", { text: "Derivation B" }), treeNode(witness.second, report.grammar, (report.input || {}).tokens, 0))
      );
      stack.append(card("Witness", el("div", { class: "stack" }, meta, grid)));
    }
    if (ambiguity.note) stack.append(callout(ambiguity.note, "info"));
    box.append(stack);
  }

  function renderRecovery(report) {
    const box = $("#recovery-content");
    clear(box);
    const recovery = report.recovery || {};
    const stack = el("div", { class: "stack" });
    if (!recovery.attempted) {
      stack.append(card("Recovery not attempted", el("p", { class: "muted", text: "The Earley parse succeeded. Recovery runs only after a parse failure." }), "card-accent"));
      box.append(stack);
      return;
    }
    stack.append(
      card(
        recovery.recovered ? "Recovered parse" : "Recovery failed",
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            recovery.recovered ? badge("complete parse", "ok") : badge("no complete parse", "bad"),
            badge(`${recovery.attempts} attempts`, "info"),
            badge(`${(recovery.edits || []).length} edits`, "warn")
          ),
          el("p", { class: "muted", text: "A repair is accepted only when the repaired token stream fully parses. Inserted tokens are synthetic with empty spans." })
        ),
        recovery.recovered ? "card-warn" : "card-bad"
      )
    );
    const edits = recovery.edits || [];
    if (edits.length) {
      stack.append(
        card(
          "Edits",
          table(
            ["kind", "terminal", "text", "position"],
            edits.map((edit) => [
              edit.kind === "insert" ? badge("insert", "warn") : badge("delete", "bad"),
              edit.terminal_name || String(edit.terminal),
              el("code", { class: "mono", text: JSON.stringify(edit.text || "") }),
              edit.kind === "insert" ? `before token ${edit.at}` : spanText(edit.span),
            ])
          )
        )
      );
    }
    if (recovery.diagnostics && recovery.diagnostics.length) {
      stack.append(card("Recovery diagnostics", diagList(recovery.diagnostics, $("#input").value)));
    }
    if (recovery.tree) {
      stack.append(
        card(
          "Recovered tree",
          el("div", { class: "stack" }, treeNode(recovery.tree, report.grammar, null, 0), recovery.ast && recovery.ast.available
            ? el("details", {}, el("summary", { text: "Recovered AST JSON" }), el("pre", { text: JSON.stringify(recovery.ast.tree, null, 2) }))
            : null)
        )
      );
    } else if (recovery.failure) {
      stack.append(card("Original failure", el("div", { class: "stack" }, el("p", { text: recovery.failure.description || "" }), el("p", { class: "span", text: (recovery.failure.expected_names || []).join(", ") })), "card-bad"));
    }
    box.append(stack);
  }

  function renderDiagnostics(report) {
    const box = $("#diagnostics-content");
    clear(box);
    const stack = el("div", { class: "stack" });
    const grammarSource = $("#grammar").value;
    const inputSource = $("#input").value;
    let any = false;

    if (report.grammar && report.grammar.diagnostics && report.grammar.diagnostics.length) {
      any = true;
      stack.append(card("Grammar diagnostics", diagList(report.grammar.diagnostics, grammarSource)));
    }
    if (report.input && report.input.errors && report.input.errors.length) {
      any = true;
      stack.append(card("Lexical diagnostics", diagList(report.input.errors, inputSource), "card-bad"));
    }
    if (report.earley && report.earley.error) {
      any = true;
      const error = report.earley.error;
      const expected = error.failure ? (error.failure.expected_names || []) : [];
      stack.append(
        card(
          "Earley diagnostic",
          el(
            "div",
            { class: "stack" },
            el("p", { text: error.message || "parse failed" }),
            expected.length ? el("p", { class: "span", text: `Expected: ${expected.join(", ")}` }) : null,
            error.limit ? badge(error.limit, "bad") : null
          ),
          "card-bad"
        )
      );
    }
    if (report.lalr && report.lalr.parse && report.lalr.parse.error) {
      any = true;
      const error = report.lalr.parse.error;
      stack.append(
        card(
          "LALR diagnostic",
          el(
            "div",
            { class: "stack" },
            el("p", { text: error.message || "LALR parse failed" }),
            error.kind === "conflict" ? el("p", { class: "span", text: error.conflict || "" }) : null,
            error.expected && error.expected.length
              ? el("p", { class: "span", text: `Expected: ${error.expected.map((e) => e.name || e).join(", ")}` })
              : null
          ),
          "card-warn"
        )
      );
    }
    if (report.recovery && report.recovery.diagnostics && report.recovery.diagnostics.length) {
      any = true;
      stack.append(card("Recovery diagnostics", diagList(report.recovery.diagnostics, inputSource)));
    }
    if (!any) {
      stack.append(card("No diagnostics", el("p", { class: "muted", text: "Grammar, lexer, Earley and LALR produced no errors or warnings." }), "card-accent"));
    }
    box.append(stack);
  }

  async function incrementalNow() {
    if (!state.token || !state.report) return;
    const grammar = $("#grammar").value;
    if (grammar !== state.analyzedGrammar) {
      clear($("#incremental-content"));
      $("#incremental-content").append(callout("Grammar changed. Analyze to establish a new baseline.", "info"));
      return;
    }
    const input = $("#input").value;
    const previous = state.incrementalPrevious === null ? state.analyzedInput : state.incrementalPrevious;
    try {
      const data = await api("/api/incremental", {
        method: "POST",
        body: JSON.stringify({ grammar, previous_input: previous, input }),
      });
      state.incrementalPrevious = input;
      renderIncremental(data);
    } catch (error) {
      clear($("#incremental-content"));
      $("#incremental-content").append(callout(`Incremental tokenization failed: ${error.message}`, "bad"));
    }
  }

  function renderIncremental(data) {
    const box = $("#incremental-content");
    clear(box);
    const stack = el("div", { class: "stack" });
    if (!data.ok) {
      stack.append(card("Incremental unavailable", diagList(data.diagnostics || [], $("#grammar").value), "card-bad"));
      box.append(stack);
      return;
    }
    const stats = data.stats || {};
    stack.append(
      card(
        "Incremental tokenization",
        el(
          "div",
          { class: "stack" },
          el(
            "div",
            { class: "row" },
            data.matches_full ? badge("verified against full scan", "ok") : badge("MISMATCH", "bad"),
            stats.changed ? badge("changed", "warn") : badge("unchanged", "ok"),
            stats.full_relex ? badge("full relex", "warn") : badge("prefix reused", "ok")
          ),
          statsGrid([
            ["reused tokens", stats.reused_prefix_tokens || 0, "ok"],
            ["relexed tokens", stats.relexed_tokens || 0, "warn"],
            ["prefix bytes", stats.prefix_bytes || 0],
            ["relexed bytes", stats.relexed_bytes || 0],
            ["total tokens", data.token_count || 0],
            ["lex errors", data.lex_error_count || 0, data.lex_error_count ? "bad" : "ok"],
          ]),
          el(
            "p",
            { class: "muted", text: "Tokenization reuses a sound prefix and relexes the tail. The parser invocation is a full parse; that is Braid's documented sound fallback." }
          )
        ),
        "card-accent"
      )
    );
    box.append(stack);
  }

  function scheduleIncremental() {
    if (state.incrementalTimer) clearTimeout(state.incrementalTimer);
    state.incrementalTimer = setTimeout(() => {
      state.incrementalTimer = 0;
      incrementalNow();
    }, 650);
  }

  function bindEvents() {
    $("#analyze").addEventListener("click", analyzeNow);
    $("#export-report").addEventListener("click", exportReport);
    $("#example-select").addEventListener("change", (event) => {
      const example = state.examples.find((item) => item.id === event.target.value);
      if (example) {
        applyExample(example);
        analyzeNow();
      }
    });
    for (const id of ["grammar", "input"]) {
      $(`#${id}`).addEventListener("input", () => {
        setMeta();
        if (id === "input") scheduleIncremental();
      });
    }
    document.addEventListener("keydown", (event) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        event.preventDefault();
        analyzeNow();
      }
    });
    $("#clear-log").addEventListener("click", () => {
      clear($("#log"));
      state.logCount = 0;
    });
    window.addEventListener("beforeunload", () => {
      if (state.eventSource) state.eventSource.close();
    });
  }

  function init() {
    const params = new URLSearchParams(window.location.search);
    state.token = params.get("token") || "";
    if (state.token) {
      params.delete("token");
      const query = params.toString();
      const clean = window.location.pathname + (query ? `?${query}` : "");
      history.replaceState(null, "", clean);
    }
    setupTabs();
    bindEvents();
    setMeta();
    if (!state.token) {
      chip("missing token", "bad");
      log("No capability token in the URL. Launch Braid with cargo run -p braid-studio.", "bad");
      $("#overview-content").classList.remove("hidden");
      $("#overview-empty").textContent = "Missing capability token. Reopen the URL printed by the Braid launcher.";
      return;
    }
    connectEvents();
    loadExamples();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
