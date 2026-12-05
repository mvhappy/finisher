// The `ts-tools` example's subtitle formats (plan 8L Task 9, review round 1 of #942): the SRT
// reader refuses timings out of range and keeps cue text literal; the WebVTT writer escapes what
// WebVTT would read as markup.
import { describe, expect, test } from "vitest";
import { parseSrt, renderVtt, SubtitleError } from "../../../examples/plugins/ts-tools/src/subtitles.ts";

const refused = (text: string): unknown => {
  try {
    parseSrt(text);
  } catch (e) {
    return e instanceof SubtitleError ? { code: e.code, details: e.details } : e;
  }
  return undefined;
};

describe("parseSrt", () => {
  test("a BOM, CRLF line ends and a multi-line cue", () => {
    const srt = "﻿1\r\n00:00:01,000 --> 00:00:02,500\r\nfirst line\r\nsecond line\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nnext\r\n";
    expect(parseSrt(srt)).toEqual([
      { startMs: 1000, endMs: 2500, text: "first line second line" },
      { startMs: 3000, endMs: 4000, text: "next" },
    ]);
  });

  test("an empty file has no cues", () => {
    expect(parseSrt("")).toEqual([]);
    expect(parseSrt("﻿\r\n\r\n")).toEqual([]);
  });

  test("minutes or seconds of 60 or more are refused", () => {
    expect(refused("1\n00:60:00,000 --> 01:00:01,000\nx\n")).toEqual({ code: "SRT_INVALID", details: { block: 1 } });
    expect(refused("1\n00:00:01,000 --> 00:00:60,000\nx\n")).toEqual({ code: "SRT_INVALID", details: { block: 1 } });
    expect(refused("1\n00:00:01,000 --> 00:00:02,000\nx\n\n2\n00:00:61,000 --> 00:01:02,000\ny\n")).toEqual({ code: "SRT_INVALID", details: { block: 2 } });
  });

  test("milliseconds of 1000 or more are refused", () => {
    expect(refused("1\n00:00:01,1000 --> 00:00:02,000\nx\n")).toEqual({ code: "SRT_INVALID", details: { block: 1 } });
  });

  test("an end before its start is refused", () => {
    expect(refused("1\n00:00:02,000 --> 00:00:01,000\nx\n")).toEqual({ code: "SRT_INVALID", details: { block: 1 } });
  });

  test("text is kept literal: entities and angle brackets that are no formatting tag", () => {
    const srt = "1\n00:00:01,000 --> 00:00:02,000\nTom &amp; Jerry: 1 < 2 > 0\n\n2\n00:00:03,000 --> 00:00:04,000\n<i>soft</i> <font color=\"red\">red</font> {\\an8}top\n";
    expect(parseSrt(srt).map((c) => c.text)).toEqual(["Tom &amp; Jerry: 1 < 2 > 0", "soft red top"]);
  });
});

describe("renderVtt", () => {
  test("escapes &, < and > so the text reads back as written", () => {
    const vtt = renderVtt([{ startMs: 1000, endMs: 2000, text: "Tom &amp; Jerry: 1 < 2 > 0" }]);
    expect(vtt).toBe("WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nTom &amp;amp; Jerry: 1 &lt; 2 &gt; 0\n");
  });

  test("no cues is the header alone", () => {
    expect(renderVtt([])).toBe("WEBVTT\n\n");
  });
});
