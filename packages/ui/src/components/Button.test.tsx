import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { Button } from "./Button.tsx";

it("does not submit the form it sits in unless it is given the submit type", () => {
  let submits = 0;
  render(
    <form
      onSubmit={(event) => {
        event.preventDefault();
        submits += 1;
      }}
    >
      <Button>Rename</Button>
      <Button type="submit">Save</Button>
    </form>,
  );

  fireEvent.click(screen.getByRole("button", { name: "Rename" }));
  expect(submits).toBe(0);

  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(submits).toBe(1);
});

it("is a link to its address when it has one", () => {
  render(<Button href="/docs/install">Install</Button>);

  expect(screen.getByRole("link", { name: "Install" }).getAttribute("href")).toBe("/docs/install");
  expect(screen.queryByRole("button")).toBeNull();
});
