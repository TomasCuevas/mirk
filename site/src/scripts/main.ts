import { books, bookMarkup, type Book } from "../data/books";
import { fragments, readingPrompts, readingWeek } from "../data/previews";
import { drawLandscape } from "./illustrations";

const $ = <T extends Element = HTMLElement>(selector: string): T | null => document.querySelector<T>(selector);

const fold = (text: string): string =>
  text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "");

function initLibrary(): void {
  const tools = $<HTMLElement>(".tools");
  const query = $<HTMLInputElement>(".tools input");
  const state = $<HTMLSelectElement>("#state");
  const sort = $<HTMLSelectElement>("#sort");
  const shelf = $<HTMLElement>(".shelf");
  const count = $<HTMLElement>(".count");
  const empty = $<HTMLElement>(".empty");
  if (!tools || !query || !state || !sort || !shelf || !count || !empty) return;

  function showLibrary(): void {
    const search = fold(query!.value.trim());
    const matches: Book[] = books.filter(
      (book) =>
        fold(`${book.title} ${book.author}`).includes(search) &&
        (state!.value === "all" || (state!.value === "done") === (book.page === book.total)),
    );
    if (sort!.value === "title") matches.sort((a, b) => a.title.localeCompare(b.title, "es"));
    if (sort!.value === "progress") matches.sort((a, b) => b.page / b.total - a.page / a.total);

    const done = matches.filter((book) => book.page === book.total).length;
    count!.textContent = `${matches.length} documento${matches.length === 1 ? "" : "s"} · ${matches.length - done} en curso · ${done} terminado${done === 1 ? "" : "s"}`;
    empty!.hidden = matches.length > 0;
    shelf!.innerHTML = matches.map(bookMarkup).join("");
  }

  tools.addEventListener("input", showLibrary);
  showLibrary();
}

function choices(
  group: HTMLElement,
  change: (index: number, button: HTMLButtonElement) => void,
): void {
  const buttons = Array.from(group.querySelectorAll<HTMLButtonElement>("button"));
  buttons.forEach((button, index) => {
    button.style.setProperty("--order", String(index));
    button.addEventListener("click", () => {
      buttons.forEach((candidate) => candidate.setAttribute("aria-pressed", String(candidate === button)));
      change(index, button);
    });
  });
}

function initFuturePreviews(): void {
  const times = $<HTMLElement>("#times");
  const clock = $<HTMLOutputElement>("#clock");
  const prompt = $<HTMLElement>("#prompt");
  if (times && clock && prompt) {
    choices(times, (index, button) => {
      clock.textContent = button.textContent ?? "";
      prompt.textContent = readingPrompts[index] ?? "";
    });
  }

  const days = $<HTMLElement>("#days");
  const log = $<HTMLElement>("#log");
  if (days && log) {
    choices(days, (index) => {
      const day = readingWeek[index];
      if (!day) return;
      const book = books[day.book];
      if (!book) return;
      log.innerHTML = `${book.art}<div><strong>${book.title}</strong><output>${day.date} de abril · ${day.pages} páginas</output></div>`;
    });
  }

  const stars = $<HTMLElement>("#stars");
  const rating = $<HTMLOutputElement>("#rating");
  if (stars && rating) {
    choices(stars, (index) => {
      stars.querySelectorAll<HTMLButtonElement>("button").forEach((star, starIndex) => {
        const lit = starIndex <= index;
        star.classList.toggle("lit", lit);
        star.textContent = lit ? "★" : "☆";
      });
      rating.textContent = `Tu calificación: ${index + 1} de 5`;
    });
  }
}

function initPhonePreview(): void {
  const readSample = $<HTMLButtonElement>("#read-sample");
  const closeSample = $<HTMLButtonElement>("#close-sample");
  const shelfView = $<HTMLElement>("#shelf-view");
  const readerView = $<HTMLElement>("#reader-view");
  const excerpt = $<HTMLElement>("#excerpt");
  const pageNumber = $<HTMLOutputElement>("#page-number");
  const previous = $<HTMLButtonElement>("#previous");
  const next = $<HTMLButtonElement>("#next");
  if (!readSample || !closeSample || !shelfView || !readerView || !excerpt || !pageNumber || !previous || !next) {
    return;
  }

  let page = 0;

  function turnPage(index: number): void {
    page = index;
    excerpt!.classList.toggle("first", page === 0);
    excerpt!.textContent = fragments[page] ?? "";
    pageNumber!.textContent = `Página ${page + 1} de ${fragments.length}`;
    previous!.disabled = page === 0;
    next!.disabled = page === fragments.length - 1;
  }

  previous.addEventListener("click", () => turnPage(page - 1));
  next.addEventListener("click", () => turnPage(page + 1));
  readSample.addEventListener("click", () => {
    turnPage(page);
    shelfView.hidden = true;
    readerView.hidden = false;
    closeSample.focus({ preventScroll: true });
  });
  closeSample.addEventListener("click", () => {
    readerView.hidden = true;
    shelfView.hidden = false;
    readSample.textContent = `Retomar en la página ${page + 1}`;
    readSample.focus({ preventScroll: true });
  });

  turnPage(0);
}

function initEntrance(): void {
  // The default is visible, including with reduced motion or no observer.
  if (!("IntersectionObserver" in window) || !matchMedia("(prefers-reduced-motion:no-preference)").matches) {
    return;
  }

  const entrance = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      entrance.unobserve(target);
      target.classList.replace("waiting", "entered");
    }
  });

  const targets = [
    "header",
    ".intro > *",
    ".window",
    "main h2",
    ".count",
    ".tools",
    ".book",
    "#porque .eyebrow",
    ".reasons li",
    "#descargar .soon",
    ".platforms",
    ".package",
    "#futuro > p",
    ".feature",
    "#preguntas details",
    "footer .signature",
  ];
  document.querySelectorAll<HTMLElement>(targets.join(",")).forEach((element) => {
    element.classList.add("waiting");
    entrance.observe(element);
  });
}

function start(): void {
  drawLandscape();
  initLibrary();
  initFuturePreviews();
  initPhonePreview();
  initEntrance();
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", start, { once: true });
} else {
  start();
}
