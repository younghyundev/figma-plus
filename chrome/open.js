function openDocument(manual = false) {
  const url = new URL(location.href);
  const skip = "skip_desktop_redirect";
  if (!manual && url.searchParams.getAll(skip).includes("1")) return;
  if (manual && url.searchParams.has(skip)) {
    // Keep the original encoding of all other parameters.
    url.search = url.search.slice(1).split("&")
      .filter(part => !new URLSearchParams(part).has(skip)).join("&");
  }
  if (!["https://www.figma.com", "https://figma.com"].includes(url.origin) ||
      url.username || url.password ||
      !/^\/(design|file|board|slides|proto)\/[a-zA-Z0-9_-]{1,128}(?:\/|$)/.test(url.pathname)) return;
  location.assign("figma-plus://" + url.host + url.pathname + url.search + url.hash);
}

// Leave the browser tab available if the user declines Chrome's prompt.
chrome.runtime.onMessage.addListener(message => {
  if (message === "open-document") openDocument(true);
});
if (document.prerendering) {
  document.addEventListener("prerenderingchange", () => openDocument(), {once: true});
} else {
  openDocument();
}
