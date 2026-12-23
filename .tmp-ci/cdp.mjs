const expr = process.argv[2];
const list = await (await fetch('http://127.0.0.1:9222/json')).json();
const pages = list.filter(t => t.type === 'page');
const t = pages.find(t => /icloud\.com/.test(t.url)) ?? pages[0];
if (!t) { console.log('no page'); process.exit(1); }
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: expr, userGesture: true, returnByValue: true } }));
const msg = await new Promise(res => { ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id === 1) res(m); }; });
console.log(msg.result?.result?.value ?? JSON.stringify(msg));
process.exit(0);
