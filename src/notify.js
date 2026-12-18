(() => {
  "use strict";
  // Figma Desktop stable 126.12.8, main.js (pF, gF and constructUri).
  const desktop = "126.12.8";
  const views = [
    ["DesktopPersistentUserNotificationBellView", "31e676d6603558d83ec8e92fcfc884ef3964a680a3ac839c15850dc8474e6838"],
    ["DesktopPushNotificationUnfilteredView", "56983d7a7b81fb2b022d72fbda4bff8d60895a4a94533392ba96c3f6cdfa2183"]
  ];
  const tags = {clientType: "desktop-client", commitHash: "desktop-missing"};
  const auth = userId => ({
    messageType: "auth", clientType: tags.clientType, args: {userId, anonymousUserId: null},
    tags, clientRequestedVersion: 2
  });
  const subscriptions = cacheNonce => views.map(([viewName, viewHash], i) => ({
    messageType: "subscribe", viewName, viewHash, loadType: "initial", args: i ? {cacheNonce} : {}
  }));
  const ping = {messageType: "ping"};
  const delay = attempt => Math.min(600000, 250 * 2 ** attempt);
  function address(token, userId, initial, attempt) {
    const query = new URLSearchParams(token);
    const params = {userId, anonUserId: "", ...tags, requestedProtocolVersion: 2,
      ...(initial ? {preload: "{}"} : {}), desktop: JSON.stringify(desktop),
      connectionType: initial ? "initial" : "reconnect", reconnect: attempt};
    for (const [key, value] of Object.entries(params)) query.set(key, value);
    return "wss://www.figma.com/api/livegraph?" + query;
  }

  function mutations(subs, emit) {
    const tables = new Map();
    return changes => {
      for (const {viewName, args} of subs) {
        const push = viewName === views[1][0];
        const objects = changes[JSON.stringify([viewName, args])];
        if (!objects) continue;
        for (const [object, entry] of Object.entries(objects)) {
          for (const [query, delta] of Object.entries(entry.queries ?? {})) {
            if (delta.error) throw Error();
            const key = JSON.stringify([viewName, object, query]);
            if (delta.initial || !tables.has(key)) tables.set(key, new Map());
            const rows = tables.get(key);
            for (const op of ["initial", "add", "update"]) {
              for (const [id, patch] of Object.entries(delta[op] ?? {})) {
                const row = {...(op === "update" && rows.get(id)), ...patch};
                rows.set(id, row);
                if (push && row.notificationId && row.message) {
                  const {title, subtitle, body} = row.message;
                  emit({push: {id: row.notificationId, url: row.openUrl ?? "", file: row.fileKey ?? "",
                    title: title ?? "", subtitle: subtitle ?? "", body: body ?? ""}});
                }
              }
            }
            const removed = delta.remove ?? {};
            for (const id of Array.isArray(removed) ? removed : Object.keys(removed)) rows.delete(id);
          }
        }
        if (!push) {
          const bells = [...tables].filter(([key]) => JSON.parse(key)[0] === viewName)
            .flatMap(([, rows]) => [...rows.values()]).filter(row => typeof row.bell === "boolean");
          const all = bells.find(row => row.notificationSpaceId === "-1");
          emit({bell: all ? all.bell : bells.some(row => row.bell)});
        }
      }
    };
  }

  function identity(data) {
    const meta = data?.meta;
    const id = meta?.user?.id ?? meta?.user_id ?? meta?.id;
    if (typeof id === "number" && !Number.isSafeInteger(id)) return null;
    return /^(?:[1-9]\d{0,31})$/.test(String(id)) ? String(id) : null;
  }

  async function get(path, signal) {
    const response = await fetch(path, {credentials: "same-origin", redirect: "error",
      cache: "no-store", headers: {Accept: "application/json"}, signal});
    if ([401, 403].includes(response.status)) return null;
    if (!response.ok) throw Error();
    return response.json();
  }

  function start(emit) {
    let socket, controller, timer, deadline, nextPing, attempt = 0, initial = true;
    let retryAt = Infinity;
    const state = status => emit({status});
    function close() {
      retryAt = Infinity;
      clearTimeout(timer);
      controller?.abort();
      controller = null;
      if (socket) {
        socket.onclose = socket.onmessage = socket.onopen = null;
        socket.close();
        socket = null;
      }
    }
    function retry(code, status = "retry") {
      close();
      if (code === 4011) return state("auth");
      state(status);
      const wait = delay(attempt++);
      retryAt = Date.now() + wait;
      timer = setTimeout(reconnect, wait);
    }
    function reconnect() {
      if (controller || Date.now() < retryAt) return;
      retryAt = Infinity;
      clearTimeout(timer);
      connect();
    }
    async function connect() {
      state("connecting");
      deadline = Date.now() + 60000;
      controller = new AbortController();
      const {signal} = controller;
      try {
        const userId = identity(await get("/api/user", signal));
        if (signal.aborted) return;
        if (!userId) return retry(0, "login");
        const data = await get("/api/desktop/livegraph_client/page_load_token", signal);
        if (signal.aborted) return;
        if (!data) return retry(0, "login");
        const token = data.meta?.page_load_token;
        if (data.error || typeof token !== "string") throw Error();
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        const subs = subscriptions(Array.from(bytes, b => b.toString(16).padStart(2, "0")).join(""));
        const apply = mutations(subs, emit);
        nextPing = Infinity;
        socket = new WebSocket(address(token, userId, initial, attempt));
        initial = false;
        const send = message => socket.send(JSON.stringify(message));
        socket.onopen = () => send(auth(userId));
        socket.onclose = event => retry(event.code);
        const pending = new Set(subs.map(sub => sub.viewName));
        let authenticated = false;
        socket.onmessage = event => {
          try {
            const frame = JSON.parse(event.data);
            switch (frame.messageType) {
              case "authFail": return retry(4011);
              case "requestError": case "serverError": return retry(0);
              case "viewSubscriptionFailed": return retry(0, "subscription");
              case "authSuccess":
                authenticated = true;
                subs.forEach(send);
                nextPing = Date.now() + 30000;
                state("connected");
                break;
              case "viewLoaded":
                if (authenticated && pending.delete(frame.viewName) && !pending.size) attempt = 0;
                break;
              case "denormalizedPendingMutations":
                if (authenticated) apply(frame.mutations);
                break;
            }
            if (authenticated) deadline = Date.now() + 90000;
          } catch { retry(0); }
        };
      } catch { if (!signal.aborted) retry(0); }
    }
    // AppKit drives the heartbeat even when document timers are throttled.
    function tick() {
      if (!controller) return reconnect();
      if (Date.now() >= deadline) return retry(0);
      if (socket?.readyState === 1 && Date.now() >= nextPing) {
        socket.send(JSON.stringify(ping));
        nextPing = Date.now() + 30000;
      }
    }
    connect();
    return {tick, close};
  }
  if (typeof module !== "undefined") {
    module.exports = {auth, subscriptions, ping, delay, address, identity, start, mutations};
  } else {
    globalThis.channel = start(message => webkit.messageHandlers.notify.postMessage(message));
  }
})();
