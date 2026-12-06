import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { heightClasses } from "../../test/support/classes.ts";
import { InspectorNumber, InspectorRow } from "./Inspector.tsx";

it("a row is at least as high as a small control, so it follows the density, and nothing else sets its height", () => {
  render(<InspectorRow label="Blend" role="group" aria-label="Blend setting" />);

  expect(heightClasses(screen.getByRole("group", { name: "Blend setting" }))).toEqual(["min-h-(--control-sm)"]);
});

it("a number's field is as high as a small control, and nothing else sets its height", () => {
  render(<InspectorNumber label="Opacity" defaultValue={50} />);

  expect(heightClasses(screen.getByRole("group"))).toEqual(["h-(--control-sm)"]);
});
