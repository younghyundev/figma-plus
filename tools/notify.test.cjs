const test = require("node:test");
const assert = require("node:assert/strict");
const {auth, subscriptions, ping, delay, address, identity, start, mutations} = require("../src/notify.js");

test("desktop protocol", () => {
  assert.deepEqual(auth("123"), {messageType:"auth", clientType:"desktop-client",
    args:{userId:"123",anonymousUserId:null},tags:{clientType:"desktop-client",commitHash:"desktop-missing"},
    clientRequestedVersion:2});
  const [bell,push] = subscriptions("nonce");
  assert.equal(bell.viewName, "DesktopPersistentUserNotificationBellView");
  assert.equal(push.viewName, "DesktopPushNotificationUnfilteredView");
  assert.deepEqual(bell.args, {});
  assert.deepEqual(push.args, {cacheNonce:"nonce"});
  for (const sub of [bell,push]) {
    assert.match(sub.viewHash, /^[a-f0-9]{64}$/);
    assert.equal(sub.loadType,"initial");
    assert.equal(sub.messageType,"subscribe");
  }
  assert.deepEqual(ping, {messageType:"ping"});
  const query = new URL(address("a=b","123",true,0)).searchParams;
  assert.equal(query.get("a"),"b");
  assert.equal(query.get("preload"),"{}");
  assert.equal(query.get("desktop"),'"126.12.8"');
  assert.equal(new URL(address("","123",false,1)).searchParams.has("preload"),false);
  assert.deepEqual([0,1,2,12,100].map(delay),[250,500,1000,600000,600000]);
  assert.equal(identity({meta:{user:{id:"123"}}}),"123");
  assert.equal(identity({meta:{id:1e19}}),null);
});

test("merge partial push records, bell updates and removals", () => {
  const subs = subscriptions("nonce"), events = [];
  const apply = mutations(subs, e => events.push(e));
  const send = ({viewName,args},delta) => apply({
    [JSON.stringify([viewName,args])]: {object:{queries:{q:delta}}}
  });
  send(subs[1],{initial:{a:{notificationId:"1",fileKey:"F",openUrl:"https://figma.com"}}});
  send(subs[1],{update:{a:{message:{title:"Title",subtitle:"Sub",body:"Body"}}}});
  assert.deepEqual(events.pop(),{push:{id:"1",file:"F",url:"https://figma.com",title:"Title",subtitle:"Sub",body:"Body"}});
  send(subs[0],{initial:{b:{bell:true,notificationSpaceId:"-1"}}});
  send(subs[0],{update:{b:{bell:false}}});
  send(subs[0],{remove:{b:true}});
  assert.deepEqual(events,[{bell:true},{bell:false},{bell:false}]);
  assert.throws(()=>send(subs[1],{error:"failed"}));
});

test("reconnect, heartbeat, auth failure and teardown", async t => {
  const events=[], sent=[], timers=[];
  let socket, now=0, user=null;
  t.mock.method(Date,"now",()=>now);
  t.mock.method(global,"setTimeout",(fn,ms)=>timers.push({fn,ms}));
  t.mock.method(global,"clearTimeout",()=>{});
  t.mock.method(global,"fetch",async path=>({ok:true,json:async()=>({
    meta:path==="/api/user" ? {user} : {page_load_token:"k=v"}
  })}));
  const original=global.WebSocket;
  t.after(()=>{global.WebSocket=original;});
  global.WebSocket=class {
    constructor(){socket=this;this.readyState=1;}
    send(data){sent.push(JSON.parse(data));}
    close(){this.readyState=3;}
  };
  const channel=start(e=>events.push(e.status));
  await new Promise(setImmediate);
  assert.deepEqual(events,["connecting","login"]);
  user={id:"123"};
  const message=(messageType,viewName)=>socket.onmessage({data:JSON.stringify({messageType,viewName})});
  async function resume() {
    const timer=timers.shift();
    now+=timer.ms;
    await timer.fn();
    await new Promise(setImmediate);
    socket.onopen();
    assert.deepEqual(sent.shift(),auth("123"));
    message("authSuccess");
    assert.equal(events.at(-1),"connected");
    sent.shift();
    return sent.shift().args.cacheNonce;
  }
  const nonce=await resume();
  assert.match(nonce,/^[0-9a-f]{32}$/);
  for (const sub of subscriptions(nonce)) message("viewLoaded",sub.viewName);
  now+=30000;
  channel.tick();
  assert.deepEqual(sent.shift(),ping);
  message("serverError");
  assert.equal(events.at(-1),"retry");
  assert.equal(timers[0].ms,250);
  assert.notEqual(await resume(),nonce);
  message("viewSubscriptionFailed");
  await resume();
  socket.onclose({code:4011});
  assert.equal(events.at(-1),"auth");
  assert.equal(timers.length,0);
  const second=start(e=>events.push(e.status));
  await new Promise(setImmediate);
  message("authFail");
  assert.equal(events.at(-1),"auth");
  assert.equal(timers.length,0);
  second.close();
  channel.close();
});

function harness(t) {
  let now = 0;
  const timers = [], sockets = [], states = [];
  t.mock.method(Date, "now", () => now);
  t.mock.method(global, "setTimeout", (fn, ms) => timers.push({fn, ms}));
  // Keep cancelled callbacks to simulate a timer already queued for dispatch.
  t.mock.method(global, "clearTimeout", () => {});
  t.mock.method(global, "fetch", async () => ({ok:true, json:async () =>
    ({meta:{id:"123", page_load_token:"k=v"}})}));
  const original = global.WebSocket;
  t.after(() => { global.WebSocket = original; });
  global.WebSocket = class {
    constructor() { sockets.push(this); }
    send() {}
    close() {}
    message(messageType, viewName) {
      this.onmessage({data:JSON.stringify({messageType, viewName})});
    }
  };
  const channel = start(e => states.push(e.status));
  t.after(channel.close);
  return {channel, timers, sockets, states, advance(ms) { now += ms; }};
}

test("one failed subscription keeps backing off until both distinct views load", async t => {
  const {timers, sockets, states, advance} = harness(t);
  const [bell, push] = subscriptions("nonce");
  await new Promise(setImmediate);
  for (let i = 0; i < 15; i++) {
    const socket = sockets.at(-1);
    socket.message("authSuccess");
    socket.message("viewLoaded", bell.viewName);
    socket.message("viewLoaded", bell.viewName);
    socket.message("viewSubscriptionFailed", push.viewName);
    assert.equal(states.at(-1), "subscription");
    const timer = timers.shift();
    assert.equal(timer.ms, Math.min(250 * 2 ** i, 600000));
    advance(timer.ms);
    timer.fn();
    await new Promise(setImmediate);
  }
  const socket = sockets.at(-1);
  socket.message("authSuccess");
  socket.message("viewLoaded", push.viewName);
  socket.message("viewLoaded", bell.viewName);
  socket.message("serverError");
  assert.equal(timers.shift().ms, 250);
});

test("native tick and queued JS retry open only one connection in either order", async t => {
  const {channel, timers, sockets, advance} = harness(t);
  await new Promise(setImmediate);
  for (const nativeFirst of [true, false]) {
    const count = sockets.length;
    sockets.at(-1).onclose({code:1006});
    const {fn, ms} = timers.shift();
    advance(ms - 1);
    channel.tick();
    await new Promise(setImmediate);
    assert.equal(sockets.length, count);
    advance(5000);
    if (nativeFirst) {
      assert.equal(channel.tick(), undefined);
      await new Promise(setImmediate);
      assert.equal(sockets.length, count + 1);
      fn();
    } else {
      fn();
      channel.tick();
    }
    await new Promise(setImmediate);
    assert.equal(sockets.length, count + 1);
  }
  sockets.at(-1).onclose({code:4011});
  advance(600000);
  channel.tick();
  await new Promise(setImmediate);
  assert.equal(sockets.length, 3);
});
