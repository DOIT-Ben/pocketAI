/** Sticky quick-jump nav for the long settings page: smooth scroll on click, scroll-spy for the active chip. */
export function initJumpNav(nav: HTMLElement, scroller: HTMLElement): void {
  const btns = Array.from(nav.querySelectorAll<HTMLButtonElement>("button[data-target]"));
  const targets = btns.map((b) => document.getElementById(b.dataset.target!));
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  function setCurrent(index: number) {
    btns.forEach((b, i) => b.setAttribute("aria-current", String(i === index)));
    const active = btns[index];
    if (active) {
      // Keep the active chip visible when the nav itself scrolls horizontally.
      const left = active.offsetLeft - nav.clientWidth / 2 + active.offsetWidth / 2;
      nav.scrollTo({ left, behavior: reduceMotion ? "auto" : "smooth" });
    }
  }

  let current = -1;
  let programmaticScroll = false;
  let settleTimer: number | null = null;

  function endProgrammaticScroll() {
    if (!programmaticScroll) return;
    programmaticScroll = false;
    if (settleTimer !== null) {
      window.clearTimeout(settleTimer);
      settleTimer = null;
    }
  }

  function spy() {
    if (scroller.clientHeight === 0) return; // tab hidden
    nav.classList.toggle("stuck", scroller.scrollTop > 2);
    if (programmaticScroll) {
      if (settleTimer !== null) window.clearTimeout(settleTimer);
      settleTimer = window.setTimeout(() => {
        settleTimer = null;
        programmaticScroll = false;
        spy();
      }, 140);
      return;
    }
    const probe = scroller.getBoundingClientRect().top + nav.offsetHeight + 12;
    let index = 0;
    targets.forEach((t, i) => {
      if (t && t.getBoundingClientRect().top <= probe) index = i;
    });
    if (scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2) {
      index = targets.length - 1;
    }
    if (index !== current) {
      current = index;
      setCurrent(index);
    }
  }

  btns.forEach((b, i) =>
    b.addEventListener("click", () => {
      const target = targets[i];
      if (!target) return;
      current = i;
      setCurrent(i);
      if (!reduceMotion) {
        programmaticScroll = true;
        if (settleTimer !== null) window.clearTimeout(settleTimer);
        settleTimer = window.setTimeout(() => {
          settleTimer = null;
          programmaticScroll = false;
        }, 480);
      }
      target.scrollIntoView({ behavior: reduceMotion ? "auto" : "smooth", block: "start" });
    }),
  );
  scroller.addEventListener("scroll", spy, { passive: true });
  scroller.addEventListener("wheel", endProgrammaticScroll, { passive: true });
  scroller.addEventListener("touchstart", endProgrammaticScroll, { passive: true });
  scroller.addEventListener("pointerdown", endProgrammaticScroll, { passive: true });
  window.addEventListener("resize", spy);
  spy();
}
