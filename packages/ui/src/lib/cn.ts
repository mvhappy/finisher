import { clsx, type ClassValue } from "clsx";

/** Joins class names, dropping falsy values. */
export function cn(...values: ClassValue[]): string {
  return clsx(values);
}

/**
 * A component's default `size-*` class with the caller's classes. When the
 * caller sets a size of its own the default is left out: two size classes on
 * one element are settled by their order in the stylesheet, not by which was
 * written last, so the larger default would win over a smaller override.
 */
export function withDefaultSize(fallback: string, className: string | undefined): string {
  const sized = (className ?? "").split(/\s+/).some((name) => name.startsWith("size-"));
  return cn(!sized && fallback, className);
}
