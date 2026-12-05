import { expect, test } from "vitest";
import { formatters } from "../src/index.ts";

test("timecode_is_locale_independent", () => {
  const frames = 24 * 3661 + 5;
  // Arabic (Egypt) writes numbers in its own digits; a timecode is an editing format and stays as it is.
  expect(formatters("ar-EG").number(12)).toBe("١٢");
  expect(formatters("ar-EG").timecode(frames, 24)).toBe("01:01:01:05");
  expect(formatters("en").timecode(frames, 24)).toBe("01:01:01:05");
  expect(formatters("en").timecode(59, 60)).toBe("00:00:00:59");
  expect(formatters("en").timecode(Number.NaN, 24)).toBe("00:00:00:00");
});

test("numbers, dates and lists are written in the locale's way", () => {
  const [en, de] = [formatters("en"), formatters("de")];
  expect(en.number(1234.5)).toBe("1,234.5");
  expect(de.number(1234.5)).toBe("1.234,5");
  expect(en.number(0.25, { style: "percent" })).toBe("25%");
  const day = Date.UTC(2026, 11, 5, 12);
  expect(en.date(day, { dateStyle: "long", timeZone: "UTC" })).toBe("December 5, 2026");
  expect(de.date(day, { dateStyle: "long", timeZone: "UTC" })).toBe("5. Dezember 2026");
  expect(en.list(["A1", "A2", "V1"])).toBe("A1, A2, and V1");
  expect(de.list(["A1", "A2", "V1"], "disjunction")).toBe("A1, A2 oder V1");
});

test("a duration is hours, minutes and seconds, without the leading units that are zero", () => {
  const en = formatters("en");
  expect(en.duration(3723)).toBe("1 hr, 2 min, 3 sec");
  expect(en.duration(125)).toBe("2 min, 5 sec");
  expect(en.duration(3600)).toBe("1 hr");
  expect(en.duration(0)).toBe("0 sec");
  expect(en.duration(3723, "long")).toBe("1 hour, 2 minutes, 3 seconds");
  expect(formatters("de").duration(125)).toBe("2 Min., 5 Sek.");
});

test("a relative time picks its unit from the distance to the given now", () => {
  const en = formatters("en");
  const now = Date.UTC(2026, 11, 5, 12);
  const [minute, hour, day] = [60_000, 3_600_000, 86_400_000];
  expect(en.relativeTime(now, now)).toBe("now");
  expect(en.relativeTime(now - 5 * minute, now)).toBe("5 minutes ago");
  expect(en.relativeTime(now + 2 * hour, now)).toBe("in 2 hours");
  expect(en.relativeTime(now - day, now)).toBe("yesterday");
  expect(en.relativeTime(now - 45 * day, now)).toBe("last month");
  expect(en.relativeTime(now - 800 * day, now)).toBe("2 years ago");
  expect(formatters("de").relativeTime(now - 3 * day, now)).toBe("vor 3 Tagen");
});

test("a file size picks its unit, in thousands", () => {
  const en = formatters("en");
  expect(en.fileSize(0)).toBe("0 bytes");
  expect(en.fileSize(999)).toBe("999 bytes");
  expect(en.fileSize(1500)).toBe("1.5 kB");
  expect(en.fileSize(2_500_000_000)).toBe("2.5 GB");
  expect(formatters("de").fileSize(1500)).toBe("1,5 kB");
});

test("sorting puts numbers inside names in counting order", () => {
  const names = ["Clip 10", "clip 2", "Clip 1", "Äther", "Zebra"];
  expect(names.toSorted(formatters("en").compare)).toEqual(["Äther", "Clip 1", "clip 2", "Clip 10", "Zebra"]);
  // Swedish sorts Ä after Z.
  expect(names.toSorted(formatters("sv").compare)).toEqual(["Clip 1", "clip 2", "Clip 10", "Zebra", "Äther"]);
});
