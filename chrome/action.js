chrome.action.onClicked.addListener(async tab => {
  if (!tab.id) return;
  try {
    await chrome.tabs.sendMessage(tab.id, "open-document");
  } catch {
    // No receiving script on unrelated pages.
  }
});
