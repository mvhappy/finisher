import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { Screen } from "./Screen.tsx";

it("is a picture named by its label", () => {
  render(<Screen slate="Reel 2" label="The second reel" />);
  expect(screen.getAllByRole("img", { name: "The second reel" })).toHaveLength(1);
});

it("is a picture named by its slate when it has no label", () => {
  render(<Screen slate="Reel 2" />);
  expect(screen.getAllByRole("img", { name: "Reel 2" })).toHaveLength(1);
});

it("is decoration, not a picture, when it has neither", () => {
  render(<Screen />);
  expect(screen.queryByRole("img")).toBeNull();
});
