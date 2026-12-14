function openDocument() {
  const url = new URL(location.href);
  if (!["https://www.figma.com", "https://figma.com"].includes(url.origin) ||
      url.username || url.password ||
      !/^\/(design|file|board|slides|proto)\/[a-zA-Z0-9_-]{1,128}(?:\/|$)/.test(url.pathname)) return;
  location.assign("figma-plus://" + url.host + url.pathname + url.search + url.hash);
}

// Leave the browser tab available if the user declines Chrome's prompt.
chrome.runtime.onMessage.addListener(message => {
  if (message === "open-document") openDocument();
});
if (document.prerendering) {
  document.addEventListener("prerenderingchange", openDocument, {once: true});
} else {
  openDocument();
}
