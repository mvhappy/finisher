import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { Screen } from "./Screen.tsx";

it("is a picture named by its label, else by its slate, and decoration when it has neither", () => {
  const { rerender } = render(<Screen slate="Reel 2" label="The second reel" />);
  expect(screen.getByRole("img").getAttribute("aria-label")).toBe("The second reel");

  rerender(<Screen slate="Reel 2" />);
  expect(screen.getByRole("img").getAttribute("aria-label")).toBe("Reel 2");

  rerender(<Screen />);
  expect(screen.queryByRole("img")).toBeNull();
});
