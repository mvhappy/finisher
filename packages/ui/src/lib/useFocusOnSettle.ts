import { useEffect, useRef, type RefObject } from "react";

/**
 * A card that drops its buttons once a decision is made would leave keyboard
 * focus on nothing. Give the card this ref and `tabIndex={-1}`: when `settled`
 * turns true and focus has fallen to the page, it moves to the card.
 */
export function useFocusOnSettle<T extends HTMLElement>(settled: boolean): RefObject<T | null> {
  const ref = useRef<T>(null);
  const was = useRef(settled);
  useEffect(() => {
    if (settled && !was.current) {
      const active = document.activeElement;
      if (active === null || active === document.body) ref.current?.focus({ preventScroll: true });
    }
    was.current = settled;
  }, [settled]);
  return ref;
}
