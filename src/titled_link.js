(() => {
  const id = "NODE_ID";
  const row = document.querySelector(
    `[data-node-id="${id}"], [data-node-id="${id.replace(":", "-")}"], [data-testid="layer-row-${id}"]`
  );
  const name = row?.querySelector('[data-testid="layer-name"], [data-testid="layer-row-name"], [class*="layerName"], [class*="layer_name"]');
  return (name?.textContent || row?.getAttribute("data-layer-name") || "").slice(0, 800);
})()
