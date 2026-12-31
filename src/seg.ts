/** Segmented control with a spring-sliding thumb. Buttons carry data-id. */
export function segmented(root: HTMLElement, onPick: (id: string) => void) {
  const thumb = root.querySelector<HTMLElement>(".thumb")!;
  const btns = Array.from(root.querySelectorAll<HTMLButtonElement>("button"));
  let current = btns[0].dataset.id!;
  let initialized = false;
  let lastRootWidth = -1;

  function place(animate: boolean) {
    const b = btns.find((x) => x.dataset.id === current) ?? btns[0];
    if (root.offsetWidth > 0) {
      lastRootWidth = root.offsetWidth;
    }
    if (!animate) thumb.style.transition = "none";
    thumb.style.width = `${b.offsetWidth}px`;
    thumb.style.transform = `translateX(${b.offsetLeft}px)`;
    btns.forEach((x) => x.setAttribute("aria-current", String(x === b)));
    if (!animate) {
      void thumb.offsetWidth; // flush so the next change animates
      thumb.style.transition = "";
    }
  }

  btns.forEach((b) =>
    b.addEventListener("click", () => {
      if (b.dataset.id === current) return;
      current = b.dataset.id!;
      if (!initialized) {
        initialized = true;
        root.dataset.ready = "true";
      }
      place(true);
      onPick(current);
    }),
  );
  // Fonts and window resizes change button widths: re-place without animation only when width changes.
  new ResizeObserver(() => {
    if (!initialized) return;
    const w = root.offsetWidth;
    if (w <= 0) {
      lastRootWidth = 0;
      return;
    }
    if (w === lastRootWidth) return;
    lastRootWidth = w;
    place(false);
  }).observe(root);

  return {
    set(id: string, animate = false) {
      if (initialized && id === current) return;
      current = id;
      const shouldAnimate = initialized && animate;
      place(shouldAnimate);
      if (!initialized) {
        initialized = true;
        root.dataset.ready = "true";
      }
    },
  };
}
