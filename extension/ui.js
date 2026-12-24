// Modnip's button, menu and questions on web pages live in their own shadow root, so a site's
// styles can't stretch, hide or restyle them (and Modnip's styles can't touch the site).

const MODNIP_UI_CSS = `
* { box-sizing: border-box; }
.modnip-open {
  position: fixed; right: 20px; bottom: 20px; z-index: 2147483000;
  display: inline-flex; align-items: center; gap: 4px; width: auto; max-width: calc(100vw - 40px);
  padding: 6px 8px 6px 12px; border-radius: 999px;
  background: #2b2340; color: #fff;
  font: 600 13px/1 system-ui, -apple-system, "Segoe UI", sans-serif;
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.25); opacity: 0.94;
}
a.modnip-open { gap: 8px; color: #fff; text-decoration: none; }
.modnip-open:hover { opacity: 1; }
.modnip-main { display: inline-flex; align-items: center; gap: 8px; min-width: 0; color: #fff; text-decoration: none; padding: 2px 4px 2px 0; }
.modnip-main span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.modnip-open img { flex: none; display: block; width: 18px; height: 18px; border-radius: 4px; }
.modnip-open.installed { background: #24533b; }
.modnip-open.update { background: #7a4a12; }
.modnip-hide, .modnip-caret {
  flex: none; width: 22px; height: 22px; border: 0; border-radius: 50%; padding: 0; margin: 0;
  background: transparent; color: #e4def2; font: 15px/22px system-ui, sans-serif; cursor: pointer;
}
.modnip-caret { font-size: 12px; }
.modnip-hide:hover, .modnip-caret:hover { background: rgba(255, 255, 255, 0.18); color: #fff; }
.modnip-menu {
  position: absolute; right: 0; bottom: calc(100% + 8px); min-width: 220px; max-width: calc(100vw - 40px); max-height: 320px; overflow: auto;
  padding: 6px; border-radius: 12px; background: #fff; color: #2b2340;
  box-shadow: 0 8px 28px rgba(0, 0, 0, 0.28); font: 13px/1.3 system-ui, -apple-system, "Segoe UI", sans-serif;
}
.modnip-menu[hidden] { display: none; }
.modnip-menu-head { padding: 6px 10px 4px; font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; color: #6e6b78; }
.modnip-menu-item { display: block; padding: 7px 10px; border-radius: 8px; color: #2b2340; text-decoration: none; }
a.modnip-menu-item:hover { background: #efeaff; }
.modnip-menu-item.done { color: #6e6b78; }
.modnip-ask {
  position: fixed; right: 20px; bottom: 72px; z-index: 2147483001; width: max-content; max-width: min(340px, calc(100vw - 40px));
  padding: 12px 14px; border-radius: 14px; background: #2b2340; color: #fff;
  box-shadow: 0 8px 28px rgba(0, 0, 0, 0.3); font: 13px/1.4 system-ui, -apple-system, "Segoe UI", sans-serif;
}
.modnip-ask p { margin: 0 0 10px; }
.modnip-ask div { display: flex; flex-wrap: wrap; gap: 6px; }
.modnip-ask button {
  border: 0; border-radius: 8px; padding: 6px 10px; margin: 0; cursor: pointer;
  background: rgba(255, 255, 255, 0.14); color: #fff; font: 600 12px/1 system-ui, sans-serif;
}
.modnip-ask button:hover { background: rgba(255, 255, 255, 0.24); }
.modnip-ask button.main { background: #8b78e6; }
.modnip-ask label.modnip-remember { display: flex; align-items: center; gap: 6px; margin-top: 10px; font-size: 12px; color: #e4def2; cursor: pointer; }
.modnip-ask label.modnip-remember input { margin: 0; accent-color: #8b78e6; }
`;

/** The shadow root Modnip's page elements go in, made on first use. */
function modnipLayer() {
  let host = document.getElementById("modnip-ui");
  if (!host?.shadowRoot) {
    host = document.createElement("div");
    host.id = "modnip-ui";
    // Out of the page's layout: its children are fixed to the window.
    host.style.cssText = "all: initial !important; position: fixed !important; right: 0 !important; bottom: 0 !important; width: 0 !important; height: 0 !important; z-index: 2147483000 !important;";
    const root = host.attachShadow({ mode: "open" });
    const style = document.createElement("style");
    style.textContent = MODNIP_UI_CSS;
    root.append(style);
    document.documentElement.append(host);
  }
  return host.shadowRoot;
}
