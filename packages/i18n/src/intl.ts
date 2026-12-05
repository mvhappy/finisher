// Numbers, dates, durations, relative times, file sizes, lists and sorting go through `Intl` with
// the locale. Timecode does not: it is an editing format, the same in every language.

export interface Formatters {
  number(value: number, options?: Intl.NumberFormatOptions): string;
  date(value: Date | number, options?: Intl.DateTimeFormatOptions): string;
  /** A length of time in whole seconds, as hours, minutes and seconds. */
  duration(seconds: number, style?: "long" | "short" | "narrow"): string;
  /** `then` as seen from `now` ("5 minutes ago", "tomorrow"). The caller owns the clock. */
  relativeTime(then: Date | number, now: Date | number): string;
  /** A size in bytes with the unit that fits it, in thousands (kB, MB, GB). */
  fileSize(bytes: number): string;
  list(items: Iterable<string>, type?: "conjunction" | "disjunction" | "unit"): string;
  /** A sort order for names as people read them: the locale's alphabet, `Clip 2` before `Clip 10`. */
  compare(a: string, b: string): number;
  /** Non-drop-frame timecode, `HH:MM:SS:FF`. The same in every locale. */
  timecode(frames: number, fps: number): string;
}

const SIZE_UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte", "petabyte"] as const;

/** Seconds per unit, largest first: a relative time uses the first unit the distance fills. */
const RELATIVE_UNITS: readonly (readonly [Intl.RelativeTimeFormatUnit, number])[] = [
  ["year", 365 * 86_400],
  ["month", 30 * 86_400],
  ["day", 86_400],
  ["hour", 3_600],
  ["minute", 60],
  ["second", 1],
];

function timecode(frames: number, fps: number): string {
  if (!Number.isFinite(frames) || !Number.isInteger(fps) || fps <= 0) return "00:00:00:00";
  const total = Math.max(0, Math.floor(frames));
  const seconds = Math.floor(total / fps);
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60, total % fps].map((n) => String(n).padStart(2, "0")).join(":");
}

function build(locale: string): Formatters {
  // An `Intl` formatter is costly to make and free to reuse: one per options, for this locale.
  const made = new Map<string, unknown>();
  const once = <T>(kind: string, options: object | undefined, make: () => T): T => {
    const key = `${kind} ${JSON.stringify(options ?? {})}`;
    if (!made.has(key)) made.set(key, make());
    return made.get(key) as T;
  };
  const number = (value: number, options?: Intl.NumberFormatOptions) => once("number", options, () => new Intl.NumberFormat(locale, options)).format(value);
  return {
    number,
    date: (value, options) => once("date", options, () => new Intl.DateTimeFormat(locale, options)).format(value),
    duration(seconds, style = "short") {
      const total = Math.max(0, Math.round(seconds));
      const parts = { hours: Math.floor(total / 3600), minutes: Math.floor(total / 60) % 60, seconds: total % 60 };
      // Zero units are left out, but no time at all still reads "0 sec".
      const options: Intl.DurationFormatOptions = total === 0 ? { style, secondsDisplay: "always" } : { style };
      return once("duration", options, () => new Intl.DurationFormat(locale, options)).format(parts);
    },
    relativeTime(then, now) {
      const seconds = (Number(then) - Number(now)) / 1000;
      const [unit, size] = RELATIVE_UNITS.find(([, s]) => Math.abs(seconds) >= s) ?? (["second", 1] as const);
      return once("relative", undefined, () => new Intl.RelativeTimeFormat(locale, { numeric: "auto" })).format(Math.round(seconds / size), unit);
    },
    fileSize(bytes) {
      const last = SIZE_UNITS.length - 1;
      let power = Math.min(last, Math.floor(Math.log10(Math.max(1, Math.abs(bytes))) / 3));
      // 999 960 bytes would round to "1,000 kB": it is 1 MB.
      if (power < last && Math.abs(bytes) / 1000 ** power >= 999.95) power++;
      return number(bytes / 1000 ** power, { style: "unit", unit: SIZE_UNITS[power] as string, unitDisplay: power === 0 ? "long" : "short", maximumFractionDigits: 1 });
    },
    list: (items, type = "conjunction") => once("list", { type }, () => new Intl.ListFormat(locale, { type })).format(items),
    compare: (a, b) => once("collator", undefined, () => new Intl.Collator(locale, { numeric: true })).compare(a, b),
    timecode,
  };
}

const byLocale = new Map<string, Formatters>();

/** The formatters of a locale. The same object for the same locale, so it is safe to hold in a render. */
export function formatters(locale: string): Formatters {
  let found = byLocale.get(locale);
  if (found === undefined) byLocale.set(locale, (found = build(locale)));
  return found;
}
