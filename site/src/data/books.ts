// Palette mirrors the design-system tokens in design/system.md. Keeping the
// values here lets the same illustrations render at build time and on the client.
export const colors = {
  canvas: "#0a0714",
  fg: "#f2eef9",
  fgMuted: "#a79fbb",
  brandMid: "#c47aa8",
  info: "#a9b8f0",
  warning: "#e0b78d",
  success: "#8fd6b4",
  danger: "#e58a95",
} as const;

const { canvas: ink, fg: paper, brandMid: rose, info: blue, warning: warm, success: green, danger: red } = colors;

const repeat = (count: number, draw: (index: number) => string): string =>
  Array.from({ length: count }, (_, index) => draw(index)).join("");

export function randomStream(seed: number): () => number {
  return () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
}

function jacket(background: string, foreground: string, art: string): string {
  return `<span class="cover" aria-hidden="true"><svg viewBox="0 0 200 300" color="${foreground}"><rect width="200" height="300" fill="${background}"/>${art}</svg></span>`;
}

const beetle = `<g stroke="${ink}" fill="none" stroke-linecap="round">
  <path d="M-4-51Q-15-79-45-84M-16-25-37-46-43-70-63-85M-19-4-49-17-56-36-73-42M-17 21-40 38-52 63-74 68" stroke-width="2"/>
  <path d="M-8-28-37-46-43-71M-15-3-49-17-56-37M-12 19-40 38-52 63" stroke-width="5"/>
  <path fill="${ink}" d="M0-56Q-17-56-17-37Q-29-31-29-17Q-42 44 0 58Z"/>
  ${repeat(11, (i) => `<path d="M${-3 - i * 2.1}-15 Q${-4 - i * 3.6} 26 -4 ${51 - i * 0.75}" stroke="${warm}" opacity=".72" stroke-width=".75"/>`)}
  <path d="M-25-19Q-14-23 0-20M-15-37Q-5-34 0-35" stroke="${warm}"/></g>`;

const kafka = jacket(
  `color-mix(in srgb,${red} 54%,${warm})`,
  ink,
  `<text y="28" x="103" class="writer">FRANZ KAFKA</text><text y="61" x="103" font-size="21">La metamorfosis</text>
  <g transform="translate(105 177) rotate(23)">${beetle}<g transform="scale(-1 1)">${beetle}</g></g>
  <path d="M21 272h158M21 276h158" stroke="${ink}"/>`,
);

const rng = randomStream(782);

const nights = jacket(
  `color-mix(in srgb,${ink} 65%,${blue})`,
  paper,
  `${repeat(90, () => `<circle cx="${rng() * 200}" cy="${rng() * 215}" r="${rng() * 0.85}" fill="${paper}"/>`)}
  <text x="103" y="29" class="writer">FIÓDOR DOSTOYEVSKI</text>
  <text x="102" y="71" font-size="39">Noches</text><text x="102" y="105" font-size="39" font-style="italic">blancas</text>
  <circle cx="115" cy="186" r="57" fill="${paper}"/>
  <g fill="${ink}"><path d="M0 189l37 18v-23q13-30 26 0v27h58v-19h15v20l64-19v107H0zM47 175l3-33 3 33M125 194l4-58 4 58"/>
  ${repeat(22, (i) => `<rect x="${i * 10}" y="${197 + rng() * 18}" width="13" height="30"/>`)}
  ${repeat(56, () => `<rect x="${rng() * 200}" y="${213 + rng() * 15}" width="2" height="3" fill="${warm}"/>`)}
  ${repeat(72, (i) => `<rect x="${42 + rng() * 88}" y="${234 + i * 0.93}" width="${rng() * 50}" height=".8" opacity="${rng()}" fill="${blue}"/>`)}
  <path d="M0 205v95h66l-49-95M200 205v95h-39l31-95"/></g>`,
);

const leaf = `color-mix(in srgb,${ink} 67%,${green})`;

function sprig(): string {
  return (
    `<path d="M0 0Q21-40 0-90" stroke="${leaf}" fill="none" stroke-width="1.8"/>` +
    repeat(9, (i) =>
      `<g transform="translate(${10 * Math.sin(i * 0.35)} ${-i * 9 - 7}) rotate(${i % 2 ? 48 : -58})"><path d="M0 0Q-11-10 0-25Q9-10 0 0" fill="${leaf}"/><path d="M0 0v-21" stroke="${green}" stroke-width=".6"/></g>`,
    ) +
    `<g transform="translate(0 -92)">${repeat(7, (i) => `<ellipse transform="rotate(${i * 51})" cy="-8" rx="5" ry="9" fill="${rose}"/>`)}<circle r="5" fill="${warm}"/></g>`
  );
}

const garden = jacket(
  `color-mix(in srgb,${paper} 65%,${warm})`,
  leaf,
  `<g>${repeat(8, (i) => `<g transform="translate(${i % 2 ? 194 : 10} ${[96, 96, 198, 198, 300, 300, 275, 275][i]}) rotate(${i % 2 ? -14 : 14})">${sprig()}</g>`)}</g>
  <g transform="translate(101 325) rotate(-29)">${sprig()}</g><g transform="translate(103 325) rotate(29)">${sprig()}</g>
  <g transform="translate(100 -31) rotate(141)">${sprig()}</g><g transform="translate(107 -31) rotate(219)">${sprig()}</g>
  <text x="104" y="91" class="writer">F. H. BURNETT</text><g font-size="36" font-style="italic"><text x="102" y="131">El</text><text x="102" y="164">jardín</text><text x="102" y="196">secreto</text></g>`,
);

const sea = `color-mix(in srgb,${blue} 51%,${green})`;

const whale = jacket(
  sea,
  ink,
  `<text x="103" y="30" class="writer">HERMAN MELVILLE</text><text x="103" y="79" font-size="37" letter-spacing="-2">Moby Dick</text>
  <circle cx="145" cy="135" r="32" fill="${paper}"/>
  <path fill="${ink}" d="M67 252Q126 166 68 158Q27 153 15 123Q44 115 97 139Q132 102 180 102Q172 122 131 146Q101 164 144 243Z"/>
  ${repeat(16, (i) => `<path d="M${25 + i * 3} 129 Q${60 + i * 3} 155 100 151Q${96 + i} 172 ${85 + i * 3} 215" stroke="${sea}" stroke-width=".6" fill="none" opacity=".65"/>`)}
  ${repeat(28, (i) => `<path transform="translate(${-rng() * 95} ${189 + i * 4.2})" d="M0 4q17-12 34 0t34 0t34 0t34 0t34 0t34 0t34 0t34 0t34 0v120H0Z" fill="${ink}" stroke="${sea}" stroke-width="1.6"/>`)}`,
);

const blood = `color-mix(in srgb,${red} 77%,${ink})`;

const castle = jacket(
  ink,
  blood,
  `<text x="103" y="31" class="writer">BRAM STOKER</text><text x="103" y="81" font-size="47" letter-spacing="-2">Drácula</text>
  <circle cx="103" cy="198" r="78" fill="${blood}"/>
  <path fill="${ink}" d="M0 185l53 56 15-28 14-4v-36l-5 2 12-38 10 36-5-2v19l10-7v-29l-3 3 10-48 10 48-4-3v37l9 6v-22l-3 3 8-28 8 28-3-3v41l14 13 50-41v112H0Z"/>
  ${repeat(12, () => `<path d="M0 0Q8-6 13 1Q19-7 26 0Q16-2 13 6Q11-1 0 0" fill="${ink}" transform="translate(${34 + rng() * 42} ${128 + rng() * 69}) scale(${rng() * 0.57 + 0.24}) rotate(-20)"/>`)}
  <path d="M89 180v9m22-23v7m0 9v8m20-3v7m-20 10v9" stroke="${warm}" stroke-width="2"/>`,
);

export { kafka, nights, garden, whale, castle };

export interface Book {
  title: string;
  author: string;
  art: string;
  page: number;
  total: number;
}

export const books: Book[] = [
  { title: "La metamorfosis", author: "Franz Kafka", art: kafka, page: 48, total: 112 },
  { title: "Noches blancas", author: "Fiódor Dostoyevski", art: nights, page: 79, total: 96 },
  { title: "El jardín secreto", author: "Frances Hodgson Burnett", art: garden, page: 65, total: 320 },
  { title: "Moby Dick", author: "Herman Melville", art: whale, page: 402, total: 624 },
  { title: "Drácula", author: "Bram Stoker", art: castle, page: 418, total: 418 },
];

export const bookMarkup = (book: Book): string => {
  const percent = Math.round((100 * book.page) / book.total);
  const finished = book.page === book.total;
  return `<div class="${finished ? "book finished" : "book"}">${book.art}<span class="bar"><i style="inline-size:${percent}%"></i></span><strong>${book.title}</strong><span class="author">${book.author}</span><span class="stats">${percent} % <span>${book.total} págs.</span></span></div>`;
};
