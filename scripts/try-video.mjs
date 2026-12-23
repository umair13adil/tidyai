import { chromium } from "playwright-core";
import fs from "node:fs";
const b = await chromium.launch({ channel: "msedge" });
const p = await b.newPage();
await p.addInitScript(() => {
  const pic = (n) => { const c = document.createElement("canvas"); c.width = 1200; c.height = n % 2 ? 1600 : 900; const x = c.getContext("2d"); for (let i = 0; i < 400; i++) { x.fillStyle = `hsl(${(i * 37 + n * 60) % 360} 70% 50%)`; x.fillRect(Math.random() * 1200, Math.random() * 1600, 200, 200); } return c.toDataURL("image/jpeg").split(",")[1]; };
  window.__TAURI_INTERNALS__ = { transformCallback: () => 1, invoke: async (c, a) => { if (c === "pictures_thumb") return pic(Number(a.path)); throw "no " + c; } };
});
await p.goto("http://localhost:1420/", { waitUntil: "networkidle" });
await p.waitForTimeout(3000);
for (const [style, shape] of [["polaroid", "story"], ["film", "wide"]]) {
  const r = await p.evaluate(async ([style, shape]) => {
    const m = await import("/src/lib/memories.ts"); const { videoKind } = await import("/src/lib/made.ts");
    const { w, h } = m.shapes[shape]; const kind = await videoKind(w, h);
    const photos = await Promise.all([1, 2, 3, 4, 5, 6].map((n) => m.load({ path: String(n), name: "", date: "2019-07-0" + n, width: 1, height: 1, faces: [] }, "vintage")));
    const s = { photos, title: "Summer", subtitle: "July 2019", dates: true, style, look: "vintage", w, h };
    const music = new AudioBuffer({ numberOfChannels: 1, length: 44100 * 4, sampleRate: 44100 }); music.getChannelData(0).forEach((_, i, d) => (d[i] = Math.sin(i / 16) * 0.4));
    const canMusic = await m.canAddMusic(kind); const t = performance.now();
    const v = await m.makeVideo(s, kind, canMusic ? music : null, () => {}, new AbortController().signal);
    let o = ""; for (let i = 0; i < v.length; i += 32768) o += String.fromCharCode(...v.subarray(i, i + 32768));
    return { info: { codec: kind.codec, canMusic, seconds: m.duration(s), ms: Math.round(performance.now() - t), bytes: v.length, share: !!navigator.canShare?.({ files: [new File([v], "a.mp4", { type: "video/mp4" })] }) }, data: btoa(o) };
  }, [style, shape]);
  console.log("RESULT", style, JSON.stringify(r.info));
  fs.writeFileSync(`${style}.mp4`, Buffer.from(r.data, "base64"));
}
await b.close();
