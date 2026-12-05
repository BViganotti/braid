#!/usr/bin/env node
/*
 * End-to-end Studio test.
 *
 * Run after `cargo build --release -p braid-studio`:
 *   NODE_PATH=<directory containing playwright> node tests/studio_e2e.mjs
 *
 * The test starts the real binary, drives a real Chromium, edits the real
 * editors and asserts on rendered analysis views. It is not a mock UI test.
 */
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";

const require = createRequire(import.meta.url);
let chromium;
try {
  ({ chromium } = require("playwright"));
} catch (error) {
  console.error("Playwright is required for this test.", error.message);
  process.exit(2);
}

const PORT = process.env.BRAID_E2E_PORT || "43119";
const TOKEN = randomBytes(16).toString("hex");
const BASE = `http://127.0.0.1:${PORT}`;
const BIN = process.env.BRAID_BIN || path.join(process.cwd(), "target", "release", "braid");

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitForServer() {
  for (let i = 0; i < 80; i += 1) {
    try {
      const response = await fetch(`${BASE}/api/health`);
      if (response.ok) return;
    } catch (_) {
      // not up yet
    }
    await sleep(100);
  }
  throw new Error("Braid server did not start");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

let stepNumber = 0;
function step(name) {
  stepNumber += 1;
  console.log(`step ${stepNumber}: ${name}`);
}

function findChromium() {
  if (process.env.BRAID_CHROMIUM && existsSync(process.env.BRAID_CHROMIUM)) {
    return process.env.BRAID_CHROMIUM;
  }
  const cache = path.join(os.homedir(), "Library", "Caches", "ms-playwright");
  if (!existsSync(cache)) return null;
  const entries = readdirSync(cache)
    .filter((name) => name.startsWith("chromium-"))
    .sort()
    .reverse();
  for (const entry of entries) {
    for (const arch of ["chrome-mac-arm64", "chrome-mac", "chrome-linux"]) {
      const base = path.join(cache, entry, arch);
      const candidates = [
        path.join(base, "Google Chrome for Testing.app", "Contents", "MacOS", "Google Chrome for Testing"),
        path.join(base, "chrome-linux", "chrome"),
      ];
      for (const candidate of candidates) {
        if (existsSync(candidate)) return candidate;
      }
    }
  }
  return null;
}

async function launchBrowser() {
  try {
    return await chromium.launch({ headless: true });
  } catch (error) {
    const executablePath = findChromium();
    if (!executablePath) throw error;
    return chromium.launch({ headless: true, executablePath });
  }
}

async function main() {
  const child = spawn(BIN, ["--no-open", "--port", PORT, "--token", TOKEN], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  let serverLog = "";
  child.stdout.on("data", (chunk) => {
    serverLog += chunk.toString();
  });
  child.stderr.on("data", (chunk) => {
    serverLog += chunk.toString();
  });

  let browser;
  try {
    await waitForServer();
    browser = await launchBrowser();
    const page = await browser.newPage({ viewport: { width: 1440, height: 1100 } });
    const consoleErrors = [];
    const pageErrors = [];
    const external = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });
    page.on("pageerror", (error) => pageErrors.push(error.message));
    page.on("request", (request) => {
      const url = request.url();
      if (!url.startsWith(BASE) && !url.startsWith("data:")) external.push(url);
    });

    step("goto");
    await page.goto(`${BASE}/?token=${TOKEN}`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(
      () => document.querySelectorAll("#example-select option").length >= 5,
      { timeout: 10000 }
    );
    await page.waitForFunction(
      () =>
        document.querySelector("#grammar").value.includes("grammar Json") &&
        document.querySelector("#status-chip").textContent === "accepted",
      { timeout: 15000 }
    );

    step("initial analysis");
    const title = await page.title();
    assert(title.includes("Braid"), `unexpected title ${title}`);

    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.click("#export-report"),
    ]);
    assert(download.suggestedFilename() === "braid-analysis.json", "export filename");
    const exportPath = await download.path();
    const exported = JSON.parse(readFileSync(exportPath, "utf8"));
    assert(exported.ok === true, "exported report is not ok");
    assert(exported.grammar && exported.grammar.name === "Json", "exported grammar name");
    assert(exported.earley.accepted === true, "exported Earley acceptance");
    assert(exported.lalr.clean === true, "exported LALR cleanliness");

    // Tokens view
    step("tokens view");
    await page.click('.tab[data-tab="tokens"]');
    await page.waitForSelector("#panel-tokens tbody tr");
    const tokenRows = await page.locator("#panel-tokens tbody tr").count();
    assert(tokenRows >= 5, `expected JSON token rows, got ${tokenRows}`);

    // AST view (JSON example is unambiguous)
    step("ast view");
    await page.click('.tab[data-tab="ast"]');
    await page.waitForSelector("#panel-ast .tree-branch");
    const astText = await page.locator("#panel-ast").innerText();
    assert(astText.includes("object") || astText.includes("pair"), "AST missing JSON nodes");
    assert(astText.includes("token round-trip"), "AST did not report a token round-trip");
    const [astDownload] = await Promise.all([
      page.waitForEvent("download"),
      page.click("#download-ast"),
    ]);
    assert(astDownload.suggestedFilename() === "braid-ast.json", "AST export filename");
    const exportedAst = JSON.parse(readFileSync(await astDownload.path(), "utf8"));
    assert(exportedAst.kind === "value", "AST export root kind");
    assert(
      Array.isArray(exportedAst.children) && exportedAst.children[0].kind === "object",
      "AST export object child"
    );

    // Calculator: precedence-resolved conflicts and ambiguity witness.
    step("calc example");
    await page.selectOption("#example-select", "calc");
    await page.waitForFunction(
      () =>
        document.querySelector("#grammar").value.includes("grammar Calc") &&
        document.querySelector("#status-chip").textContent === "accepted",
      { timeout: 15000 }
    );
    step("conflicts view");
    await page.click('.tab[data-tab="conflicts"]');
    await page.waitForSelector("#panel-conflicts .card");
    const conflictText = await page.locator("#panel-conflicts").innerText();
    assert(conflictText.includes("shift/reduce"), "expected shift/reduce conflict visibility");
    assert(conflictText.includes("precedence"), "expected precedence explanation");

    step("ambiguity view");
    await page.click('.tab[data-tab="ambiguity"]');
    const ambiguityText = await page.locator("#panel-ambiguity").innerText();
    assert(ambiguityText.includes("Witness"), "expected an ambiguity witness");
    const witnessTrees = await page.locator("#panel-ambiguity .witness").count();
    assert(witnessTrees === 2, `expected two witness trees, got ${witnessTrees}`);

    step("items view");
    await page.click('.tab[data-tab="items"]');
    await page.waitForSelector("#panel-items .state-card");
    const states = await page.locator("#panel-items .state-card").count();
    assert(states >= 4, `expected LALR item sets, got ${states}`);

    step("tree view");
    await page.click('.tab[data-tab="tree"]');
    const treeText = await page.locator("#panel-tree").innerText();
    assert(treeText.includes("Earley"), "Earley tree panel missing");
    assert(treeText.includes("expr"), "parse tree without expr nodes");

    // Malformed input triggers bounded recovery.
    step("malformed input");
    await page.fill("#input", "1 + + 2");
    await page.click("#analyze");
    await page.waitForFunction(
      () => {
        const text = document.querySelector("#status-chip").textContent;
        return text === "recovered" || text === "parse failed";
      },
      { timeout: 15000 }
    );
    step("recovery view");
    await page.click('.tab[data-tab="recovery"]');
    const recoveryText = await page.locator("#panel-recovery").innerText();
    assert(recoveryText.includes("Recovery"), "recovery panel missing");
    assert(
      recoveryText.includes("Edits") || recoveryText.includes("no complete parse"),
      "recovery produced neither edits nor a failure"
    );

    // Incremental tokenization view after an edit.
    step("back to json");
    await page.selectOption("#example-select", "json");
    await page.waitForFunction(
      () =>
        document.querySelector("#grammar").value.includes("grammar Json") &&
        document.querySelector("#status-chip").textContent === "accepted",
      { timeout: 15000 }
    );
    step("incremental view");
    await page.click('.tab[data-tab="incremental"]');
    await page.fill("#input", '{"a": 1, "b": 2}');
    try {
      await page.waitForFunction(
        () => {
          const panel = document.querySelector("#panel-incremental");
          return (
            panel &&
            panel.innerText.includes("verified against full scan") &&
            panel.textContent.includes("reused tokens")
          );
        },
        { timeout: 10000 }
      );
    } catch (incrementalError) {
      console.error("incremental panel:", await page.locator("#panel-incremental").innerText());
      console.error("console errors:", consoleErrors);
      throw incrementalError;
    }
    const incrementalText = await page.locator("#panel-incremental").textContent();
    assert(incrementalText.includes("reused tokens"), "incremental stats missing");

    // Diagnostics panel must be reachable and say something.
    step("diagnostics view");
    await page.click('.tab[data-tab="diagnostics"]');
    const diagnosticsText = await page.locator("#panel-diagnostics").innerText();
    assert(diagnosticsText.length > 0, "diagnostics panel is empty");

    mkdirSync(path.join(process.cwd(), "target", "e2e"), { recursive: true });
    await page.screenshot({
      path: path.join(process.cwd(), "target", "e2e", "studio.png"),
      fullPage: true,
    });

    assert(external.length === 0, `external requests observed: ${external.join(", ")}`);
    assert(pageErrors.length === 0, `page errors: ${pageErrors.join("; ")}`);
    assert(
      consoleErrors.length === 0,
      `console errors: ${consoleErrors.join("; ")}`
    );

    console.log(
      JSON.stringify(
        {
          ok: true,
          title,
          tokenRows,
          states,
          witnessTrees,
          screenshot: "target/e2e/studio.png",
        },
        null,
        2
      )
    );
  } catch (error) {
    console.error("E2E failed:", error.message);
    if (serverLog) console.error("server log:\n", serverLog);
    process.exitCode = 1;
  } finally {
    if (browser) await browser.close();
    child.kill("SIGTERM");
    await sleep(150);
  }
}

main();
