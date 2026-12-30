// Drives the real app on a running emulator, with `hop` on this computer as the
// other device. Needs adb, playwright-core, and two builds with HOP_TESTABLE=1:
//   node scripts/android-test.mjs <old.apk> <new.apk> <new version> <screenshot folder>
// With TV=1 it expects an Android TV instead of a phone, and uses its remote.
// The builds must have HOP_UPDATE_URL=http://10.0.2.2:8787/latest.json, and
// <new.apk>.sig must hold a signature by the key in app/src-tauri/updater.pub.
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { _android } from "playwright-core";

const [oldApk, newApk, newVersion, shots] = process.argv.slice(2);
const pkg = "io.github.abenezerfekadu.hop";
const hop = resolve(import.meta.dirname, "../target/release/hop");
const work = mkdtempSync(join(tmpdir(), "hop-android-"));
mkdirSync(shots, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const adb = (...a) => execFileSync("adb", a, { encoding: "utf8", maxBuffer: 1 << 28, timeout: 120_000 }).trim();
const sh = (cmd) => adb("shell", cmd);
const sha = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const tv = process.env.TV === "1";
const began = Date.now();
const ok = (text) => console.log(`ok  ${text} (${Math.round((Date.now() - began) / 1000)} s in)`);
function shot(name) {
  const file = join(shots, `${name}.png`);
  writeFileSync(file, execFileSync("adb", ["exec-out", "screencap", "-p"], { maxBuffer: 1 << 26 }));
  // A small copy in the log, for reading results without downloading them.
  if (process.env.SHOTS_IN_LOG) {
    try {
      const small = execFileSync("convert", [file, "-resize", "320x", "-quality", "55", "jpg:-"], { timeout: 20_000 });
      console.log(`SHOT ${name} ${small.toString("base64")}`);
    } catch (e) {
      console.log(`no picture of ${name}: ${e.message.slice(0, 200)}`);
    }
  }
}
function check(value, what) {
  if (!value) throw new Error(what);
}
async function until(what, seconds, test) {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    try {
      const got = await test();
      if (got) return got;
    } catch {}
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(500);
  }
}

const running = [];
function start(name, ...args) {
  const p = spawn(hop, ["--data-dir", join(work, name), "--name", "Test laptop", ...args]);
  p.out = "";
  for (const s of [p.stdout, p.stderr]) s.on("data", (d) => (p.out += d));
  p.done = new Promise((r) => p.on("exit", (code) => r(code)));
  running.push(p);
  return p;
}

/** Some of these calls wait forever when the app hangs. */
const within = (seconds, what, work) =>
  Promise.race([work, sleep(seconds * 1000).then(() => { throw new Error(`timed out: ${what}`); })]);

async function page() {
  for (let left = 4; ; left--) {
    let device;
    try {
      [device] = await within(30, "finding the emulator", _android.devices());
      const view = await within(90, "finding the app's page", device.webView({ pkg }));
      const p = await within(40, "connecting to the app's page", view.page());
      p.setDefaultTimeout(60_000);
      await p.getByRole("heading", { name: "What to send" }).waitFor();
      return p;
    } catch (e) {
      // After a restart, the page found can be the one that just went away.
      if (left === 0) throw e;
      console.log(`      looking again: ${e.message.split("\n")[0]}`);
      await within(10, "letting go of the emulator", device?.close()).catch(() => {});
      await sleep(3000);
    }
  }
}
const front = () => sh(`am start -n ${pkg}/.MainActivity`);
const home = () => sh("input keyevent HOME");
/** The emulator's own home screen sometimes hangs. The message about that covers what is under it. */
async function uncover() {
  if (/Application Not Responding: com\.google\.android\.apps\.nexuslauncher/.test(sh("dumpsys window windows"))) {
    console.log("      the emulator's home screen hangs, closing it");
    sh("am force-stop com.google.android.apps.nexuslauncher");
    await sleep(1500);
  }
}
async function back() {
  await uncover();
  sh("input keyevent BACK");
}
const invoke = (p, command, args = {}) =>
  p.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);

/** Presses the first thing on the screen whose description matches. */
async function tap(what, really = true) {
  if (!really) return false;
  await uncover();
  sh("uiautomator dump /sdcard/ui.xml");
  const node = sh("cat /sdcard/ui.xml").match(/<node[^>]*>/g)?.find((n) => what.test(n));
  const at = node?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
  if (!at) return false;
  const [x1, y1, x2, y2] = at.slice(1).map(Number);
  sh(`input tap ${(x1 + x2) / 2} ${(y1 + y2) / 2}`);
  return true;
}

const resumed = () => sh("dumpsys activity activities | grep -i resumedactivity").trim();
const phone = (p) => invoke(p, "code").then((c) => c.text);

/** Just after starting, the emulator can be too busy to open any app in time. */
async function settled() {
  const cpu = () => sh("head -1 /proc/stat").split(/\s+/).slice(1).map(Number);
  const from = Date.now();
  for (let calm = 0; calm < 3 && Date.now() - from < 180_000; ) {
    const a = cpu();
    await sleep(4000);
    const spent = cpu().map((v, i) => v - a[i]);
    calm = spent[3] / spent.reduce((x, y) => x + y) > 0.6 ? calm + 1 : 0;
  }
  console.log(`      the emulator settled after ${Math.round((Date.now() - from) / 1000)} s`);
}

/** Presses arrows on the remote until something is chosen, then OK. */
async function choose(p, name, ways) {
  const at = () => p.evaluate(() => {
    const e = document.activeElement;
    return (e.getAttribute("aria-label") || e.innerText || e.id).trim();
  });
  const seen = [];
  for (const way of ways) {
    if (seen.at(-1)?.startsWith(name)) break;
    sh(`input keyevent DPAD_${way}`);
    await sleep(600);
    seen.push(await at());
  }
  console.log(`      remote: ${seen.map((s) => s.replace(/\s+/g, " ").slice(0, 30)).join(" > ")}`);
  check(seen.at(-1)?.startsWith(name), `the remote can't reach ${name}`);
  sh("input keyevent DPAD_CENTER");
}

/** Android TV, with nothing but the keys of its remote. */
async function television() {
  await settled();
  adb("install", "-r", oldApk);
  sh(`monkey -p ${pkg} -c android.intent.category.LEANBACK_LAUNCHER 1`);
  const p = await page();
  const s = await invoke(p, "snapshot");
  console.log(`      ${s.settings.device_name}, files ${s.files}, folders ${s.folders}, camera ${s.camera}, ${await p.evaluate(() => `${innerWidth}x${innerHeight}`)}`);
  check(s.tv, "it isn't recognised as a TV");
  await sleep(1500);
  shot("1-start");
  ok("starts from the TV's home screen");

  const film = join(work, "film.bin");
  writeFileSync(film, randomBytes(300_000_000));
  const sender = start("laptop", "send", film, "--to", (await invoke(p, "code")).text);
  await p.getByRole("button", { name: "Accept" }).waitFor();
  await sleep(500);
  shot("2-offer");
  await choose(p, "Accept", ["DOWN", "DOWN", "DOWN"]);
  check((await sender.done) === 0, `sending to the TV failed: ${sender.out}`);
  check(sh('sha256sum "/sdcard/Download/Hop/film.bin"').startsWith(sha(film)), "the received file differs");
  await p.getByRole("heading", { name: /Received from/ }).waitFor();
  await sleep(500);
  shot("3-received");
  ok(`laptop to TV, 300 MB, accepted with the remote: ${sender.out.match(/Done.*/)[0]}`);

  await choose(p, "Settings", ["LEFT", "LEFT", "LEFT", "DOWN", "DOWN", "DOWN"]);
  await p.getByRole("button", { name: /^Appearance/ }).waitFor();
  shot("4-settings");
  await choose(p, "This device", ["RIGHT", "UP", "UP", "UP"]);
  await p.getByLabel("Name others see").waitFor();
  await choose(p, "name", ["DOWN", "DOWN"]);
  await sleep(2500);
  shot("5-name");
  const keyboard = /mInputShown=true/.test(sh("dumpsys input_method"));
  check(keyboard, "OK on a text field doesn't open the keyboard");
  sh("input keyevent BACK");
  await sleep(1000);
  sh("input keyevent BACK");
  await p.getByRole("button", { name: /^Appearance/ }).waitFor();
  sh("input keyevent BACK");
  await p.getByRole("heading", { name: "What to send" }).waitFor();
  ok("settings, text fields and Back work with the remote");
  await updates(p);
}

async function main() {
  // A fresh emulator updates Google's apps, which closes others while they run.
  try { sh("pm disable-user --user 0 com.android.vending"); } catch (e) { console.log(e.message); }
  sh("settings put global hide_error_dialogs 1");
  // Old WebViews hold on to a font from Google Play services, and Android
  // closes every app showing one when that stops. So there, test without it,
  // as on phones that never had it.
  const webview = Number(sh("dumpsys package com.google.android.webview").match(/versionName=(\d+)/)?.[1]);
  const google = webview >= 124;
  console.log(`      WebView ${webview}, ${google ? "with" : "without"} Google Play services`);
  if (!google) sh("pm disable-user --user 0 com.google.android.gms");
  await settled();
  adb("install", "-r", oldApk);
  sh(`pm grant ${pkg} android.permission.POST_NOTIFICATIONS`);

  // Another app shares a file with Hop, which isn't running yet.
  const video = join(work, "holiday video.bin");
  writeFileSync(video, randomBytes(60_000_000));
  adb("push", video, "/sdcard/Download/holiday video.bin");
  sh("am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d 'file:///sdcard/Download/holiday%20video.bin'");
  const id = await until("the file to be indexed", 30, () =>
    sh("content query --uri content://media/external/file --projection _id:_display_name")
      .split("\n").find((l) => l.includes("holiday video.bin"))?.match(/_id=(\d+)/)[1]);
  sh(`am start -a android.intent.action.SEND -t application/octet-stream --grant-read-uri-permission ` +
    `-d content://media/external/file/${id} --eu android.intent.extra.STREAM content://media/external/file/${id} -n ${pkg}/.MainActivity`);
  let p = await page();
  await p.getByText("holiday video.bin").waitFor();
  shot("1-shared");
  ok("a file shared from another app is ready to send");

  if (google) {
    // Google Play services stops when it updates. Hop must not go with it.
    const pid = sh(`pidof ${pkg}`);
    await sleep(5000);
    sh("am force-stop com.google.android.gms");
    await sleep(5000);
    check(sh(`pidof ${pkg} || true`) === pid, "Hop was closed together with Google Play services");
    ok("keeps running when Google Play services stops");
  }

  const receiver = start("laptop", "receive", "--yes", "--into", join(work, "in"));
  const laptop = await until("the laptop's code", 30, () => receiver.out.match(/hop1\S+/)?.[0]);
  // The emulator's network has no multicast, like many home routers.
  await p.getByRole("button", { name: /Test laptop/ }).waitFor({ timeout: 90_000 });
  shot("2-found");
  ok("found the laptop by itself");
  await p.getByRole("button", { name: "Use a Hop code" }).click();
  await p.getByLabel("Or paste it").fill(laptop);
  await sleep(500);
  shot("2-code");
  await p.locator("dialog").getByRole("button", { name: "Send", exact: true }).click();
  await p.getByRole("heading", { name: "Sent to Test laptop" }).waitFor({ timeout: 120_000 });
  check(sha(video) === sha(join(work, "in", "holiday video.bin")), "the sent file differs");
  shot("3-sent");
  ok(`phone to laptop, 60 MB, file intact: ${receiver.out.match(/Done.*/)[0]}`);

  // An installed app goes over as its installer. Choosing it comes last here:
  // the code is given first, and what is picked then leaves right away.
  await p.getByRole("button", { name: "Use a Hop code" }).click();
  await p.getByLabel("Or paste it").fill(laptop);
  await p.getByRole("button", { name: "Choose what to send" }).click();
  await p.locator("dialog").getByRole("button", { name: "Apps" }).click();
  await p.locator("dialog label").filter({ hasText: /^\s*Hop/ }).click();
  await sleep(500);
  shot("3-apps");
  await p.getByRole("button", { name: "Send to the scanned device" }).click();
  await p.getByRole("heading", { name: "Sent to Test laptop" }).nth(1).waitFor({ timeout: 180_000 });
  const installed = sh(`sha256sum $(pm path ${pkg} | cut -d: -f2)`).split(" ")[0];
  const apk = readdirSync(join(work, "in")).find((f) => f.endsWith(".apk"));
  check(apk && sha(join(work, "in", apk)) === installed, "the sent app differs");
  ok(`an installed app was sent as ${apk}`);

  // The emulator's camera looks at a poster with a Hop code.
  if (process.env.POSTER) {
    await p.getByRole("button", { name: "Scan a code" }).click();
    await until("the question about the camera", 20, () => tap(/text="(?:While using the app|Only this time)"/i));
    await sleep(700);
    shot("3-scanning");
    console.log(`      camera: ${sh("dumpsys media.camera | grep -A3 'Active Camera Clients'").replace(/\s+/g, " ").slice(0, 300)}`);
    await p.locator("dialog").getByRole("button", { name: "Apps" }).waitFor();
    shot("3-scanned");
    await back();
    await p.locator("dialog").waitFor({ state: "detached" });
    // Leaving the scanner is no error, by its button or by Back.
    for (const leave of [() => p.getByRole("button", { name: "Cancel" }).click({ timeout: 5000 }), back]) {
      await p.getByRole("button", { name: "Scan a code" }).click();
      await leave().catch(() => {}); // It may have read the code already.
      await p.getByText("Point the camera").waitFor({ state: "detached" });
      await sleep(1000);
      check(!(await p.getByRole("alert").count()), `leaving the scanner shows ${await p.getByRole("alert").allInnerTexts()}`);
      if (await p.locator("dialog").count()) {
        await back();
        await p.locator("dialog").waitFor({ state: "detached" });
      }
    }
    const active = () => sh("dumpsys media.camera").match(/Active Camera Clients:([\s\S]*?)\n\s*\n/)?.[1] ?? "";
    await until(`the camera to be off, still used: ${active()}`, 10, () => !active().includes(pkg));
    ok(`scans a code ${google ? "with" : "without"} Google Play services`);
  }

  // The phone receives while the app is off screen.
  const big = join(work, "big.bin");
  writeFileSync(big, randomBytes(1_500_000_000));
  let sender = start("laptop2", "send", big, "--to", await phone(p));
  await p.getByRole("button", { name: "Accept" }).waitFor();
  shot("4-offer");
  await p.getByRole("button", { name: "Accept" }).click();
  await p.getByRole("heading", { name: /Receiving from|Received from/ }).waitFor();
  shot("5-receiving");
  home();
  const service = sh(`dumpsys activity services ${pkg}`).includes("isForeground=true");
  // Pause and continue with the notification's buttons.
  const press = (action) => sh(`run-as ${pkg} am broadcast --user 0 -a ${action} -n ${pkg}/.ActionReceiver`);
  const notice = () => sh("dumpsys notification --noredact");
  await until("progress in the notification", 20, () => /android\.progress=Integer \([1-9]/.test(notice()));
  sh("cmd statusbar expand-notifications");
  await sleep(700);
  shot("5-notification");
  press("pause");
  await until("the notification to say paused", 10, () => /android\.text=String \(Paused\)/.test(notice()));
  await until("the laptop to hear of it", 10, () => sender.out.includes("Paused"));
  await sleep(1000);
  const held = await invoke(p, "snapshot").then(() => sh("dumpsys notification --noredact").match(/android\.progress=Integer \((\d+)/)[1]);
  shot("5-paused");
  await sleep(3000);
  check(notice().includes(`android.progress=Integer (${held})`), "it kept moving while paused");
  press("resume");
  sh("cmd statusbar collapse");
  ok(`paused at ${held}% and continued from the notification`);
  check((await sender.done) === 0, `sending to the phone failed: ${sender.out}`);
  check(sh('sha256sum "/sdcard/Download/Hop/big.bin"').startsWith(sha(big)), "the received file differs");
  check(service, "no foreground service during the transfer");
  ok(`laptop to phone, 1.5 GB, with Hop off screen: ${sender.out.match(/Done.*/)[0]}`);
  await until("the service to stop", 10, () => !sh(`dumpsys activity services ${pkg}`).includes("isForeground=true"));
  ok("the background service stops when the transfer is done");

  // Kept reachable in the background, a request arrives as a notification.
  front();
  const settings = (await invoke(p, "snapshot")).settings;
  await invoke(p, "save_settings", { settings: { ...settings, background: true } });
  await sleep(3000);
  const code = await phone(p);
  home();
  await sleep(75_000);
  sender = start("laptop3", "send", "--text", "are you there?", "--to", code);
  await until("a notification", 40, () => sh("dumpsys notification --noredact").includes("wants to send you something"));
  front();
  await p.getByRole("button", { name: "Accept" }).click();
  await p.getByText("are you there?").waitFor();
  check((await sender.done) === 0, "text to the background app failed");
  ok("a request after 75 s in the background arrives as a notification");

  // The network goes away and comes back.
  sh("svc wifi disable; svc data disable");
  await sleep(4000);
  sh("svc wifi enable; svc data enable");
  await sleep(12_000);
  sender = start("laptop4", "send", "--text", "back again", "--to", await phone(p));
  await p.getByRole("button", { name: "Accept" }).click();
  await p.getByText("back again").waitFor();
  check((await sender.done) === 0, "text after losing the network failed");
  ok("works again after losing the network");

  const checks = (await invoke(p, "checks")).checks;
  for (const c of checks) console.log(`      ${c.status}: ${c.name}, ${c.summary}`);
  check(!checks.some((c) => c.status === "fail"), "a self-check fails");
  await p.getByRole("button", { name: "History" }).click();
  await p.getByText("holiday video.bin").first().waitFor();
  await sleep(500);
  shot("6-history");
  await p.getByRole("button", { name: "Settings" }).click();
  await sleep(500);
  shot("6-settings");
  await p.getByRole("button", { name: /^Appearance/ }).click();
  await p.getByRole("button", { name: "Dark" }).click();
  await p.getByRole("button", { name: "ocean" }).click();
  await sleep(700);
  shot("6-look");
  await back();
  await p.getByRole("button", { name: /^Appearance/ }).waitFor();
  await back();
  await p.getByRole("heading", { name: "What to send" }).waitFor();
  ok("history, themes and the back button work");
  await updates(p);
}

/** An update appears, downloads, and replaces the app. */
async function updates(p) {
  const before = (await invoke(p, "snapshot")).settings.device_name + (await phone(p)).slice(0, 80);
  const manifest = JSON.stringify({
    version: newVersion,
    platforms: { android: { url: "http://10.0.2.2:8787/new.apk", signature: readFileSync(`${newApk}.sig`, "utf8") } },
  });
  const server = createServer((q, r) => r.end(q.url === "/latest.json" ? manifest : readFileSync(newApk))).listen(8787);
  // The look is Hop's own setting, not something the page keeps.
  await p.evaluate(() => localStorage.clear());
  sh(`am force-stop ${pkg}`);
  await sleep(3000);
  front();
  await sleep(3000);
  p = await page();
  if (!tv) {
    await p.locator(':root[data-accent="ocean"][data-shade="dark"]').waitFor();
    ok("the theme is still there after a restart");
  }
  const button = p.getByRole("button", { name: "Update", exact: true });
  await button.waitFor({ timeout: 120_000 });
  await sleep(700);
  shot("7-update");
  if (tv) await choose(p, "Update", ["LEFT", "DOWN", "DOWN", "DOWN", "DOWN", "DOWN"]);
  else await button.click();
  // The first time, Android wants permission. Hop goes on when that's given.
  await until("the question about installing apps", 20, () => /com\.android\.(tv\.)?settings/.test(resumed()));
  await sleep(1500);
  shot("7-permission");
  if (tv) {
    sh("input keyevent DPAD_CENTER");
    await until("the remote to allow installing", 10, () => /allow/.test(sh(`appops get ${pkg} REQUEST_INSTALL_PACKAGES`)));
  } else sh(`appops set ${pkg} REQUEST_INSTALL_PACKAGES allow`);
  sh("input keyevent BACK");
  if (tv) {
    await sleep(6000);
    shot("7-installer");
    console.log(`      ${resumed()}`);
  }
  let stopped = false, explained = false;
  await until("the new version", 150, async () => {
    if (sh(`dumpsys package ${pkg}`).includes(`versionName=${newVersion}`)) return true;
    // Play Protect doesn't know this throwaway build. Refuse once, to see that
    // Hop explains it, then go on like its message says.
    if (await tap(/text="Got it"/i, !stopped)) {
      stopped = true;
      await p.getByText("Play Protect stopped the update").waitFor({ timeout: 15_000 });
      shot("7-stopped");
      explained = true;
      await button.click();
      return false;
    }
    if (await tap(/text="Install anyway"/i) || await tap(/text="More details"/i)) return false;
    // The first time, Android asks. Press its button like a person would.
    await tap(/text="(?:Update|Install)"[^>]*package="[^"]*packageinstaller"/i);
    return false;
  });
  check(explained || !stopped, "nothing said that Play Protect stopped the update");
  if (stopped) ok("explains it when Play Protect stops an update");
  server.close();
  await sleep(3000);
  front();
  p = await page();
  const after = await invoke(p, "snapshot");
  check(after.version === newVersion, `still version ${after.version}`);
  check(after.settings.device_name + (await phone(p)).slice(0, 80) === before, "the update lost this phone's identity");
  shot("8-updated");
  ok(`updated itself to ${newVersion} and kept its identity`);
}

let failed = false;
try {
  const limit = sleep(15 * 60_000).then(() => { throw new Error("the whole test took too long"); });
  await Promise.race([tv ? television() : main(), limit]);
} catch (e) {
  failed = true;
  console.log(`FAIL: ${e.message}`);
  try { shot("failure"); } catch (e) { console.log(e.message); }
  for (const r of running) console.log("--- hop\n" + r.out.slice(-1500));
  console.log(sh(`logcat -d -t 400 | grep -iE "hop|RustStdout|AndroidRuntime|chromium" | tail -120`));
  console.log(sh("logcat -d -b events -t 2000 | grep -E 'am_anr|am_crash|am_proc_died' | tail; dumpsys activity lastanr | head -80"));
  try { console.log(sh(`run-as ${pkg} sh -c 'tail -n 60 $(find . -name "hop*.log")'`)); } catch {}
}
for (const r of running) r.kill();
process.exit(failed ? 1 : 0);
