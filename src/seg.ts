/** Segmented control with a spring-sliding thumb. Buttons carry data-id. */
export function segmented(root: HTMLElement, onPick: (id: string) => void) {
  const thumb = root.querySelector<HTMLElement>(".thumb")!;
  const btns = Array.from(root.querySelectorAll<HTMLButtonElement>("button"));
  let current = btns[0].dataset.id!;
  let initialized = false;

  function place(animate: boolean) {
    const b = btns.find((x) => x.dataset.id === current) ?? btns[0];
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
  // Fonts and window resizes change button widths: re-place without animation.
  new ResizeObserver(() => {
    if (initialized) place(false);
  }).observe(root);

  return {
    set(id: string) {
      if (initialized && id === current) return;
      current = id;
      place(false);
      if (!initialized) {
        initialized = true;
        root.dataset.ready = "true";
      }
    },
  };
}
