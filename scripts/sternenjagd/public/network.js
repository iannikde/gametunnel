// Für den Gast führt dieselbe Adresse wie im Browser über GameTunnels HTTPS-Zugang.
export function connect({ onStatus, onState, onPing }) {
  const url = new URL("/play", location.href);
  url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  let socket;
  let retry;
  let slot;
  let lastFrame;
  let nextPing;
  let x = 0;
  let y = 0;

  function send(data) {
    if (slot != null && socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(data));
  }

  function input(dx, dy, boost = false) {
    if (!boost && x === dx && y === dy) return;
    x = dx;
    y = dy;
    send({ type: "input", x, y, boost });
  }

  // Nach einem Verbindungsabbruch vergessene Tastendrücke nicht endlos wiederholen.
  function stop() {
    clearTimeout(retry);
    slot = null;
    x = y = 0;
    socket?.close();
    socket = null;
  }

  function start() {
    stop();
    onStatus("connecting");
    const client = new WebSocket(url);
    socket = client;
    lastFrame = performance.now();
    nextPing = 0;
    client.onmessage = ({ data }) => {
      if (client !== socket) return;
      const msg = JSON.parse(data);
      lastFrame = performance.now();
      if (msg.type === "full") {
        stop();
        onStatus("full");
      } else if (msg.type === "hello") {
        slot = msg.slot;
        onStatus("live", slot);
        send({ type: "input", x, y, boost: false });
      } else if (msg.type === "state" && slot != null) {
        onState(msg, slot);
      } else if (msg.type === "pong") {
        onPing(Math.round(lastFrame - msg.t));
      }
    };
    client.onclose = () => {
      if (client !== socket) return;
      stop();
      onStatus("offline");
      retry = setTimeout(start, 1600);
    };
  }

  setInterval(() => {
    if (!socket) return;
    const now = performance.now();
    if (now - lastFrame > 8000) return start();
    send({ type: "input", x, y, boost: false });
    if (now >= nextPing && slot != null) {
      send({ type: "ping", t: now });
      nextPing = now + 2000;
    }
  }, 250);

  window.addEventListener("pagehide", stop);
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) start();
  });
  start();
  return { input, retry: start, rematch: () => send({ type: "rematch" }) };
}
