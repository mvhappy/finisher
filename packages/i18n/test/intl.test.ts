import { expect, test } from "vitest";
import { formatters } from "../src/index.ts";
import { hostLocaleIs, intlLacks } from "./support/host.ts";

// What these tests hold is that the locale and the options reach `Intl`, and this package's own
// arithmetic. They name digits, separators and unit symbols, never a phrase CLDR may reword.
const now = Date.UTC(2026, 11, 5, 12);
const [second, minute, hour, day] = [1_000, 60_000, 3_600_000, 86_400_000];

test("timecode_is_locale_independent", () => {
  const frames = 24 * 3661 + 5;
  // Arabic (Egypt) writes numbers in its own digits; a timecode is an editing format and stays as it is.
  expect(formatters("ar-EG").number(12)).toBe("١٢");
  expect(formatters("ar-EG").timecode(frames, 24)).toBe("01:01:01:05");
  expect(formatters("en").timecode(frames, 24)).toBe("01:01:01:05");
  expect(formatters("en").timecode(59, 60)).toBe("00:00:00:59");
  expect(formatters("en").timecode(Number.NaN, 24)).toBe("00:00:00:00");
});

test("numbers, dates and lists are written in the locale's way, with the options given", () => {
  const [en, de] = [formatters("en"), formatters("de")];
  expect(en.number(1234.5)).toBe("1,234.5");
  expect(de.number(1234.5)).toBe("1.234,5");
  expect(en.number(0.25, { style: "percent" })).toMatch(/^25\s?%$/);

  expect(en.date(now, { year: "numeric", timeZone: "UTC" })).toBe("2026");
  expect(en.date(now + 11 * hour, { day: "numeric", timeZone: "Asia/Tokyo" })).toBe("6");
  expect(de.date(now, { dateStyle: "long", timeZone: "UTC" })).not.toBe(en.date(now, { dateStyle: "long", timeZone: "UTC" }));

  const tracks = ["A1", "A2", "V1"];
  expect(en.list(tracks)).toMatch(/^A1\P{L}+A2.+V1$/u);
  expect(en.list(tracks, "disjunction")).not.toBe(en.list(tracks));
  expect(en.list(tracks, "unit")).not.toBe(en.list(tracks));
  expect(de.list(tracks)).not.toBe(en.list(tracks));
});

test("a locale the runtime has no data for is written as English, not as the machine's language", () => {
  // Swedish writes 1 234,5 and sorts Ä after Z: a machine set to it must not show through.
  hostLocaleIs("sv");
  expect(new Intl.NumberFormat("zz").format(1234.5)).not.toBe("1,234.5");
  const [zz, en] = [formatters("zz"), formatters("en")];
  expect(zz.number(1234.5)).toBe("1,234.5");
  expect(zz.date(now, { dateStyle: "long", timeZone: "UTC" })).toBe(en.date(now, { dateStyle: "long", timeZone: "UTC" }));
  expect(zz.duration(3723, "long")).toBe(en.duration(3723, "long"));
  expect(zz.relativeTime(now - 3 * day, now)).toBe(en.relativeTime(now - 3 * day, now));
  expect(zz.fileSize(1500)).toBe(en.fileSize(1500));
  expect(zz.list(["A1", "A2", "V1"])).toBe(en.list(["A1", "A2", "V1"]));
  expect(zz.compare("Äther", "Zebra")).toBeLessThan(0);
});

test("a pseudo-locale's numbers and dates are English, as its words are", () => {
  const [rtl, en, ar] = [formatters("ar-XB"), formatters("en"), formatters("ar")];
  const month = { month: "long", timeZone: "UTC" } as const;
  expect(ar.date(now, month)).not.toBe(en.date(now, month));
  expect(rtl.date(now, month)).toBe(en.date(now, month));
  expect(formatters("en-XA").number(1234.5)).toBe("1,234.5");
});

test("a duration is hours, minutes and seconds, without the units that are zero", () => {
  const en = formatters("en");
  expect(en.duration(3723)).toMatch(/^1\D+2\D+3\D+$/);
  expect(en.duration(125)).toMatch(/^2\D+5\D+$/);
  expect(en.duration(3600)).toMatch(/^1\D+$/);
  expect(en.duration(0)).toMatch(/^0\D+$/);
  expect(en.duration(Number.NaN)).toBe(en.duration(0));
  expect(en.duration(3723, "long").length).toBeGreaterThan(en.duration(3723).length);
  expect(formatters("de").duration(125)).not.toBe(en.duration(125));
});

test("a duration is written without Intl.DurationFormat where the browser lacks it", () => {
  intlLacks("DurationFormat");
  // A locale no other test has made formatters for: nothing made earlier is reused.
  const en = formatters("en-NZ");
  expect(en.duration(3723)).toMatch(/^1\D+2\D+3\D+$/);
  expect(en.duration(125)).toMatch(/^2\D+5\D+$/);
  expect(en.duration(0)).toMatch(/^0\D+$/);
  expect(en.duration(3723, "long").length).toBeGreaterThan(en.duration(3723).length);
});

test("a relative time picks its unit from the distance to the given now", () => {
  const en = formatters("en");
  expect(en.relativeTime(now, now)).not.toMatch(/\d/);
  expect(en.relativeTime(now - 5 * minute, now)).toMatch(/5 minute/);
  expect(en.relativeTime(now + 2 * hour, now)).toMatch(/2 hour/);
  expect(en.relativeTime(now - 800 * day, now)).toMatch(/2 year/);
  expect(en.relativeTime(now - 5 * minute, now)).not.toBe(en.relativeTime(now + 5 * minute, now));
  // One of a unit has a name of its own ("yesterday"), so it carries no number.
  expect(en.relativeTime(now - day, now)).not.toMatch(/\d/);
  expect(en.relativeTime(now - 40 * day, now)).toBe(en.relativeTime(now - 30 * day, now));
  expect(formatters("de").relativeTime(now - 3 * day, now)).toMatch(/3/);
  expect(formatters("de").relativeTime(now - 3 * day, now)).not.toBe(en.relativeTime(now - 3 * day, now));
});

test("a relative time that rounds up to the next unit is written in that unit", () => {
  const en = formatters("en");
  // Never "60 seconds", "24 hours", "30 days" or "12 months".
  expect(en.relativeTime(now + 59.6 * second, now)).toBe(en.relativeTime(now + minute, now));
  expect(en.relativeTime(now + 59.6 * minute, now)).toBe(en.relativeTime(now + hour, now));
  expect(en.relativeTime(now + 23.6 * hour, now)).toBe(en.relativeTime(now + day, now));
  expect(en.relativeTime(now + 29.6 * day, now)).toBe(en.relativeTime(now + 30 * day, now));
  expect(en.relativeTime(now + 364 * day, now)).toBe(en.relativeTime(now + 365 * day, now));
  expect(en.relativeTime(now - 364 * day, now)).toBe(en.relativeTime(now - 365 * day, now));
  expect(en.relativeTime(now + 59.4 * second, now)).toMatch(/59 second/);
  expect(en.relativeTime(now + 344 * day, now)).toMatch(/11 month/);
  expect(en.relativeTime(now - 0.2 * second, now)).toBe(en.relativeTime(now, now));
});

test("a file size picks its unit, in thousands", () => {
  const en = formatters("en");
  expect(en.fileSize(0)).toMatch(/^0\D+$/);
  expect(en.fileSize(999)).toMatch(/^999\D+$/);
  expect(en.fileSize(1500)).toBe("1.5 kB");
  expect(en.fileSize(2_500_000_000)).toBe("2.5 GB");
  // 999 960 bytes would round to "1,000 kB": it is 1 MB.
  expect(en.fileSize(999_960)).toBe("1 MB");
  expect(formatters("de").fileSize(1500)).toMatch(/^1,5\skB$/);
});

test("sorting puts numbers inside names in counting order", () => {
  const names = ["Clip 10", "clip 2", "Clip 1", "Äther", "Zebra"];
  expect(names.toSorted(formatters("en").compare)).toEqual(["Äther", "Clip 1", "clip 2", "Clip 10", "Zebra"]);
  // Swedish sorts Ä after Z.
  expect(names.toSorted(formatters("sv").compare)).toEqual(["Clip 1", "clip 2", "Clip 10", "Zebra", "Äther"]);
});
