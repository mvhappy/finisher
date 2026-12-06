import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";

it("renders quietly", () => {
  render(<p>Ready</p>);
  expect(screen.getByText("Ready").tagName).toBe("P");
});

it("writes an error", () => {
  console.error("export failed: %s", "disk full");
  expect(1 + 1).toBe(2);
});

it("writes a warning", () => {
  console.warn("the size prop is deprecated");
  expect(1 + 1).toBe(2);
});

it("renders a list without keys", () => {
  render(
    <ul>
      {["Cut", "Trim"].map((name) => (
        <li>{name}</li>
      ))}
    </ul>,
  );
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
});

it("updates state outside act", () => {
  let bump = () => {};
  function Counter() {
    const [count, setCount] = useState(0);
    bump = () => setCount(count + 1);
    return <output>{count}</output>;
  }
  render(<Counter />);
  bump();
  expect(screen.getByRole("status").textContent).toBe("0");
});

it("expects the warning it provokes", () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  console.warn("the size prop is deprecated");
  expect(warn).toHaveBeenCalledOnce();
});
