// The entire privileged surface exposed to the renderer.
//
// A snapshot call, consent request, and validated locale preference calls. No
// filesystem access, no collector token, no arbitrary IPC channel, no Node
// APIs. Anything the dashboard cannot do through this object, it cannot do
// at all. Turning token analytics on still needs the person's click in the
// native consent dialog that the main process shows; the renderer can only
// ask for it.

const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("quotaops", {
  version: 1,
  getSnapshot: () => ipcRenderer.invoke("quotaops:snapshot"),
  getLocale: () => ipcRenderer.invoke("quotaops:locale-get"),
  setLocale: (locale) => ipcRenderer.invoke("quotaops:locale-set", locale),
  setTokenAnalytics: (enabled) =>
    ipcRenderer.invoke("quotaops:token-analytics", enabled === true),
  // Do not expose the Electron event or arbitrary IPC subscriptions.
  onTokenConsentChanged: (callback) => {
    if (typeof callback !== "function") return () => {};
    const listener = () => callback();
    ipcRenderer.on("quotaops:token-consent-changed", listener);
    return () => ipcRenderer.removeListener("quotaops:token-consent-changed", listener);
  },
});
