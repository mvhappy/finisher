import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { heightClasses } from "../../test/support/classes.ts";
import { InspectorNumber } from "./Inspector.tsx";

it("a number's field is as high as a small control, and nothing else sets its height", () => {
  render(<InspectorNumber label="Opacity" defaultValue={50} />);

  expect(heightClasses(screen.getByRole("group"))).toEqual(["h-(--control-sm)"]);
});
