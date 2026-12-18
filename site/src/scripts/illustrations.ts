import { colors, randomStream } from "../data/books";

const { canvas: ink, fg: paper, brandMid: rose, info: blue, warning: warm } = colors;

/**
 * Paints the night scene once on three stacked canvases. The entrance
 * animation moves the finished layers; scrolling does not redraw them.
 */
export function drawLandscape(): void {
  const layers = Array.from(document.querySelectorAll<HTMLCanvasElement>(".scene canvas"));
  const [sky, peaks, woods] = layers;
  const skyCtx = sky?.getContext("2d");
  const peaksCtx = peaks?.getContext("2d");
  const woodsCtx = woods?.getContext("2d");

  if (!sky || !peaks || !woods || !skyCtx || !peaksCtx || !woodsCtx) return;

  const random = randomStream(287);
  const { width: w, height: h } = sky;
  const tint = (hex: string, opacity: number): string => {
    const alpha = Math.round(255 * opacity).toString(16).padStart(2, "0");
    return `${hex}${alpha}`;
  };

  function glow(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    rx: number,
    ry: number,
    color: string,
    alpha: number,
  ): void {
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(rx, ry);
    const wash = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    wash.addColorStop(0, tint(color, alpha));
    wash.addColorStop(1, tint(color, 0));
    ctx.fillStyle = wash;
    ctx.fillRect(-1, -1, 2, 2);
    ctx.restore();
  }

  const nightGradient = skyCtx.createLinearGradient(0, 0, 0, h);
  skyCtx.fillStyle = ink;
  skyCtx.fillRect(0, 0, w, h);
  for (const [y, color, alpha] of [
    [0, blue, 0],
    [0.18, blue, 0.06],
    [0.32, blue, 0.22],
    [0.46, rose, 0.54],
    [0.58, rose, 0.94],
    [0.7, ink, 1],
  ] as const) {
    nightGradient.addColorStop(y, tint(color, alpha));
  }
  skyCtx.fillStyle = nightGradient;
  skyCtx.fillRect(0, 0, w, h);

  glow(skyCtx, 280, 524, 650, 320, rose, 0.38);
  glow(skyCtx, 1590, 510, 690, 340, rose, 0.42);
  glow(skyCtx, 200, 555, 580, 150, warm, 0.42);
  glow(skyCtx, 1640, 544, 545, 175, warm, 0.38);
  glow(skyCtx, 954, 346, 698, 408, ink, 0.92);

  for (let i = 0; i < 1250; i++) {
    const x = random() * w;
    const y = random() * 515;
    const radius = 0.3 + Math.pow(random(), 6) * 1.55;
    skyCtx.fillStyle = tint(paper, (0.15 + random() * 0.78) * (Math.abs(x - 960) < 470 ? 0.45 : 1));
    skyCtx.beginPath();
    skyCtx.arc(x, y, radius, 0, 2 * Math.PI);
    skyCtx.fill();
    if (radius > 1.76) glow(skyCtx, x, y, 8, 8, paper, 0.32);
  }

  // The last streaks of daylight.
  for (let i = 0; i < 110; i++) {
    const x = random() * w;
    const y = 343 + random() * 199;
    if (Math.abs(x - 960) > 390) {
      glow(skyCtx, x, y, 40 + random() * 210, 1 + random() * 5, paper, 0.025 + random() * 0.075);
    }
  }

  // Subdivide a skyline into steep ridges, then add smaller outcrops.
  function ridge(
    ctx: CanvasRenderingContext2D,
    points: [number, number][],
    shade: number,
    trees: number,
  ): void {
    const heights = new Float32Array(w + 1);

    function subdivide(x: number, y: number, u: number, v: number, noise: number): void {
      if (u - x <= 1) {
        heights[x] = y;
        heights[u] = v;
        return;
      }
      const mid = (x + u) >> 1;
      const z = (y + v) / 2 + (random() - 0.5) * noise;
      subdivide(x, y, mid, z, noise * 0.59);
      subdivide(mid, z, u, v, noise * 0.59);
    }

    for (let i = 1; i < points.length; i++) {
      subdivide(...points[i - 1], ...points[i], Math.min(64, (points[i][0] - points[i - 1][0]) * 0.39));
    }
    ctx.fillStyle = tint(ink, shade);
    ctx.beginPath();
    ctx.moveTo(0, h);
    for (let x = 0; x <= w; x++) ctx.lineTo(x, heights[x]);
    ctx.lineTo(w, h);
    ctx.fill();
    if (!trees) return;

    ctx.beginPath();
    for (let x = 0; x < w; x += 1 + random() * trees * 0.085) {
      const base = heights[Math.floor(x)] + 6;
      const size = trees * (0.22 + random() ** 2 * 0.94);
      const tip = base - size;
      ctx.moveTo(x, tip);
      ctx.lineTo(x + size * 0.014, base);
      ctx.lineTo(x - size * 0.014, base);
      for (let j = 1; j <= 16; j++) {
        const y = tip + (size * j) / 17;
        const spread = size * (0.012 + j * 0.009) * (0.55 + random() * 0.65);
        ctx.moveTo(x, y - size * 0.12);
        ctx.lineTo(x + spread, y);
        ctx.lineTo(x, y - size * 0.036);
        ctx.lineTo(x - spread, y + random() * size * 0.03);
      }
    }
    ctx.fill();
  }

  ridge(
    peaksCtx,
    [
      [0, 454],
      [131, 509],
      [280, 442],
      [343, 480],
      [410, 469],
      [585, 559],
      [785, 532],
      [1035, 627],
      [1275, 543],
      [1345, 560],
      [1510, 464],
      [1580, 501],
      [1740, 424],
      [1920, 505],
    ],
    0.34,
    0,
  );
  ridge(
    peaksCtx,
    [
      [0, 545],
      [154, 492],
      [216, 519],
      [298, 498],
      [558, 605],
      [634, 576],
      [965, 648],
      [1350, 613],
      [1510, 548],
      [1615, 577],
      [1810, 483],
      [1920, 463],
    ],
    0.43,
    0,
  );
  ridge(
    peaksCtx,
    [
      [0, 490],
      [160, 570],
      [334, 622],
      [436, 591],
      [695, 699],
      [1160, 747],
      [1530, 628],
      [1740, 560],
      [1830, 566],
      [1920, 508],
    ],
    0.57,
    16,
  );
  ridge(
    woodsCtx,
    [
      [0, 557],
      [158, 645],
      [258, 638],
      [620, 740],
      [1070, 830],
      [1460, 729],
      [1720, 619],
      [1920, 562],
    ],
    0.72,
    38,
  );
  ridge(
    woodsCtx,
    [
      [0, 635],
      [245, 728],
      [630, 895],
      [1240, 946],
      [1630, 789],
      [1920, 644],
    ],
    0.9,
    94,
  );
  ridge(
    woodsCtx,
    [
      [0, 812],
      [362, 942],
      [1400, 1090],
      [1690, 889],
      [1920, 778],
    ],
    1,
    206,
  );

  const grain = skyCtx.getImageData(0, 0, w, h);
  for (let i = 0; i < grain.data.length; i += 4) {
    const n = (random() - 0.5) * Math.min(22, grain.data[i] * 0.3);
    for (let j = 0; j < 3; j++) grain.data[i + j] += n;
  }
  skyCtx.putImageData(grain, 0, 0);

  for (const target of document.querySelectorAll<HTMLCanvasElement>("#dawn,#pocket-night")) {
    const thumbnail = target.getContext("2d");
    if (!thumbnail) continue;
    for (const layer of layers) {
      thumbnail.drawImage(layer, 0, 0, target.width, target.height);
    }
  }
}
