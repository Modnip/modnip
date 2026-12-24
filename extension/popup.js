const api = globalThis.browser ?? globalThis.chrome;
for (const id of ["showButton", "sendDownloads"]) {
  const box = document.getElementById(id);
  api.storage.local.get(id).then((v) => { box.checked = v[id] ?? true; });
  box.addEventListener("change", () => api.storage.local.set({ [id]: box.checked }));
}
