/* WinRust Refork: explicit, user-invoked image export. No content scripts or
 * website permissions, no private browsing, no global dialog interception. */
"use strict";
const HOST = "winrust.firefox_picker";
const MENU = "winrust-save-image";
const STAGING = "WinRust image staging";
const MAX_BYTES = 32 * 1024 * 1024;
function hex(text) {
  return Array.from(new TextEncoder().encode(text), n => n.toString(16).padStart(2, "0")).join("");
}
function unhex(text) {
  if (!/^(?:[0-9a-f]{2})*$/i.test(text)) throw Error("Invalid host response.");
  return new TextDecoder("utf-8", {fatal: true}).decode(Uint8Array.from(text.match(/../g) || [], n => parseInt(n, 16)));
}
function imageUrl(value) {
  try { const url = new URL(value); return ["https:", "http:"].includes(url.protocol) ? url : null; }
  catch (_) { return null; }
}
function nameFor(url) {
  const leaf = url.pathname.split("/").pop() || "image";
  let name;
  try { name = decodeURIComponent(leaf); } catch (_) { name = "image"; }
  return Array.from(name.replace(/[/\\\x00-\x1f\x7f]/g, "_")).slice(0, 100).join("") || "image";
}
function validToken(value) { return /^[a-f0-9]{32}$/.test(value); }
function stagedName(token) {
  if (!validToken(token)) throw Error("Invalid staging token.");
  return STAGING + "/" + token + "/image.bin";
}
function response(value) {
  if (value === "WR1 ready") return "ready";
  if (value === "WR1 ok") return "ok";
  if (value === "WR1 cancel") return "cancel";
  if (typeof value === "string" && value.startsWith("WR1 error ")) throw Error(unhex(value.slice(10)));
  throw Error("Unsupported WinRust native host response.");
}
async function waitForDownload(api, id) {
  // Subscribe before checking initial state; completion may precede attaching
  // the listener. Do not remove or change any browser-managed download.
  return new Promise((resolve, reject) => {
    let finished = false;
    const timer = setTimeout(() => complete(Error("Image download did not finish within five minutes.")), 300000);
    function complete(error, item) {
      if (finished) return;
      finished = true; clearTimeout(timer); api.downloads.onChanged.removeListener(changed);
      error ? reject(error) : resolve(item);
    }
    async function inspect() {
      try {
        const [item] = await api.downloads.search({id});
        if (!item) return complete(Error("Browser download is no longer available."));
        if (item.state === "interrupted") return complete(Error("Firefox interrupted the image download."));
        if (item.state === "complete") {
          if (item.exists !== true || item.danger !== "safe" || !item.filename ||
              !Number.isSafeInteger(item.fileSize) || item.fileSize <= 0 || item.fileSize > MAX_BYTES) {
            return complete(Error("Only safe, completed images up to 32 MiB are supported."));
          }
          complete(null, item);
        }
      } catch (error) { complete(error); }
    }
    function changed(delta) { if (delta.id === id) void inspect(); }
    api.downloads.onChanged.addListener(changed);
    void inspect();
  });
}
async function saveImage(api, source, tab, token) {
  const url = imageUrl(source);
  if (!url || tab?.incognito || tab?.cookieStoreId !== "firefox-default") throw Error("Only HTTP(S) images in normal default-context Firefox windows are supported.");
  // Verify the opt-in native host before initiating any browser download.
  if (response(await api.runtime.sendNativeMessage(HOST, "WR1 ping")) !== "ready") throw Error("WinRust native host is not ready.");
  const filename = stagedName(token);
  const id = await api.downloads.download({
    url: url.href, filename, conflictAction: "uniquify", saveAs: false, cookieStoreId: tab.cookieStoreId
  });
  const item = await waitForDownload(api, id);
  const result = response(await api.runtime.sendNativeMessage(HOST, "WR1 " + token + " " + hex(item.filename) + " " + hex(nameFor(url))));
  if (result !== "ok" && result !== "cancel") throw Error("Unexpected export result.");
  return result;
}
if (typeof browser !== "undefined") {
  browser.menus.create({id: MENU, title: "Save image as (WinRust)…", contexts: ["image"], targetUrlPatterns: ["http://*/*", "https://*/*"]});
  let busy = false;
  browser.menus.onClicked.addListener(async (info, tab) => {
    if (info.menuItemId !== MENU || busy) return;
    busy = true;
    try {
      const token = crypto.randomUUID().replace(/-/g, "");
      const result = await saveImage(browser, info.srcUrl, tab, token);
      await browser.notifications.create({
        type: "basic", title: "WinRust Image Picker",
        message: result === "ok" ? "Image exported. The Firefox staging download was kept." : "Export cancelled. The staging download remains in Downloads."
      });
    } catch (error) {
      console.error("WinRust image export failed:", error);
      await browser.notifications.create({type: "basic", title: "WinRust Image Picker", message: String(error.message || error).slice(0, 500)});
    } finally { busy = false; }
  });
}
if (typeof module !== "undefined") module.exports = {hex, unhex, imageUrl, nameFor, stagedName, response, waitForDownload, saveImage, HOST};
