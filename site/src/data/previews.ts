export interface ReadingDay {
  label: string;
  date: number;
  book: number;
  pages: number;
}

export const readingWeek: ReadingDay[] = [
  { label: "Lun", date: 6, book: 0, pages: 18 },
  { label: "Mar", date: 7, book: 1, pages: 12 },
  { label: "Mié", date: 8, book: 3, pages: 20 },
  { label: "Jue", date: 9, book: 0, pages: 5 },
  { label: "Vie", date: 10, book: 1, pages: 16 },
  { label: "Sáb", date: 11, book: 4, pages: 24 },
  { label: "Dom", date: 12, book: 4, pages: 32 },
];

export const readingPrompts = [
  "¿Unas páginas con el desayuno?",
  "¿Una pausa para leer?",
  "¿Un capítulo antes de dormir?",
];

export const fragments = [
  "Llamadme Ismael. Hace algunos años, no importa cuántos exactamente, con poco o ningún dinero en el bolsillo…",
  "…y sin nada en particular que me interesara en tierra, pensé en hacerme a la mar y ver la parte acuática del mundo.",
  "Es mi manera de espantar la tristeza y de poner en circulación la sangre.",
];
