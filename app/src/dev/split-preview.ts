// Rein lokale Testszene für die Browser-Vorschau. Kein Zugriff auf Bildschirm oder Fenstertitel.
import type { CouchPreview } from "../requests/couch";

export async function splitPreview(players: number): Promise<CouchPreview> {
  const width = 1280;
  const height = 720;
  const canvas = new OffscreenCanvas(width, height);
  const brush = canvas.getContext("2d")!;
  const colors = ["#ffcb49", "#79edee", "#ff9261", "#bcadff"];
  for (let player = 0; player < players; player++) {
    const h = players === 2 ? 720 : 360;
    const center = 300 + (player % 2) * 50;
    const middle = h * 0.49;
    brush.save();
    brush.translate((player % 2) * 640, Math.floor(player / 2) * h);
    brush.beginPath();
    brush.rect(0, 0, 640, h);
    brush.clip();
    const sky = brush.createLinearGradient(0, 0, 0, middle);
    sky.addColorStop(0, "#253b70");
    sky.addColorStop(1, "#e68976");
    brush.fillStyle = sky;
    brush.fillRect(0, 0, 640, h);
    brush.fillStyle = "#ffdda5";
    brush.beginPath();
    brush.arc(440 - player * 64, h * 0.32, h * 0.093, 0, Math.PI * 2);
    brush.fill();
    for (let i = 0; i < 2; i++) {
      brush.fillStyle = i ? "#1c2a43" : "#593f6a";
      brush.beginPath();
      brush.moveTo(0, h);
      for (let x = 0; x <= 640; x += 40)
        brush.lineTo(x, middle - h * (0.15 + Math.sin(player + x * 0.012 + i) * 0.07 + Math.sin(x * 0.09) * 0.045 - i * 0.1));
      brush.lineTo(640, h);
      brush.fill();
    }
    brush.fillStyle = "#364460";
    brush.beginPath();
    brush.moveTo(center - 20, middle);
    brush.lineTo(center + 20, middle);
    brush.lineTo(720, h);
    brush.lineTo(-80, h);
    brush.fill();
    brush.fillStyle = "#ffe5c7";
    for (let i = 1; i <= 8; i++) {
      const d = (i / 8) ** 2;
      for (const side of [-1, 1]) brush.fillRect(center + side * (17 + 290 * d), middle + d * h * 0.47, 2 + d * 10, 4 + d * 26);
    }
    brush.fillStyle = colors[player]!;
    brush.fillRect(215, h * 0.75, 210, h * 0.12);
    brush.fillRect(248, h * 0.69, 144, h * 0.09);
    brush.fillStyle = "#142641";
    brush.fillRect(258, h * 0.7, 124, h * 0.05);
    brush.fillRect(221, h * 0.86, 36, h * 0.04);
    brush.fillRect(383, h * 0.86, 36, h * 0.04);
    brush.fillStyle = "#c4334a";
    brush.fillRect(221, h * 0.79, 44, h * 0.045);
    brush.fillRect(375, h * 0.79, 44, h * 0.045);
    brush.fillStyle = "#f1f8fe";
    brush.font = "bold 28px sans-serif";
    brush.fillText(`P${player + 1}     ${112 - player * 9} km/h`, 24, 48);
    brush.strokeStyle = "#121829";
    brush.lineWidth = 7;
    brush.strokeRect(0, 0, 640, h);
    brush.restore();
  }
  const blob = await canvas.convertToBlob({ type: "image/jpeg" });
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let data = "";
  for (const byte of bytes) data += String.fromCharCode(byte);
  return { image: `data:image/jpeg;base64,${btoa(data)}`, width, height };
}
