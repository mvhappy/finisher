import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { heightClasses } from "../../test/support/classes.ts";
import { Select } from "./Select.tsx";

const ITEMS = [{ value: "h264", label: "H.264" }];

it("is as high as the control size of its size, and nothing else sets its height", () => {
  render(
    <>
      <Select items={ITEMS} aria-label="Codec" />
      <Select items={ITEMS} size="sm" aria-label="Rate" />
    </>,
  );

  expect(heightClasses(screen.getByRole("combobox", { name: "Codec" }))).toEqual(["h-(--control-md)"]);
  expect(heightClasses(screen.getByRole("combobox", { name: "Rate" }))).toEqual(["h-(--control-sm)"]);
});
