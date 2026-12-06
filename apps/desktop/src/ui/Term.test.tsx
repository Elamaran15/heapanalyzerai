// @vitest-environment jsdom
import { afterEach, expect, test } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { GLOSSARY } from "../features/glossary/terms";
import { usePrefs } from "../state/prefs";
import { Term } from "./Term";

afterEach(() => {
  cleanup();
  act(() => usePrefs.getState().setMode("expert"));
});

const button = () => screen.getByRole("button", { name: "Shallow sizes" });

test("closed by default; a click opens the definition for the current mode", () => {
  render(<Term id="shallow-size">Shallow sizes</Term>);
  expect(button().getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByText(GLOSSARY["shallow-size"].expert)).toBeNull();
  fireEvent.click(button());
  expect(button().getAttribute("aria-expanded")).toBe("true");
  expect(screen.getByText(GLOSSARY["shallow-size"].expert)).toBeTruthy();
  act(() => usePrefs.getState().setMode("plain"));
  expect(screen.getByText(GLOSSARY["shallow-size"].plain)).toBeTruthy();
});

test("Escape closes it and keeps focus on the term", () => {
  render(<Term id="shallow-size">Shallow sizes</Term>);
  button().focus();
  fireEvent.click(button());
  fireEvent.keyDown(button(), { key: "Escape" });
  expect(button().getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(button());
});

test("the popover is announced and linked to the term", () => {
  render(<Term id="heap">heap</Term>);
  fireEvent.click(screen.getByRole("button", { name: "heap" }));
  const b = screen.getByRole("button", { name: "heap" });
  const pop = document.getElementById(b.getAttribute("aria-controls")!);
  expect(pop?.getAttribute("aria-live")).toBe("polite");
  expect(pop?.textContent).toContain(GLOSSARY.heap.expert);
});

test("a click outside closes it", () => {
  render(
    <>
      <Term id="heap">heap</Term>
      <button>elsewhere</button>
    </>,
  );
  fireEvent.click(screen.getByRole("button", { name: "heap" }));
  fireEvent.pointerDown(screen.getByRole("button", { name: "elsewhere" }));
  expect(screen.getByRole("button", { name: "heap" }).getAttribute("aria-expanded")).toBe("false");
});

test("leaving the term closes it; pressing on the definition does not", () => {
  render(<Term id="heap">heap</Term>);
  const b = screen.getByRole("button", { name: "heap" });
  fireEvent.click(b);
  fireEvent.pointerDown(screen.getByText(GLOSSARY.heap.expert));
  expect(b.getAttribute("aria-expanded")).toBe("true");
  fireEvent.blur(b);
  expect(b.getAttribute("aria-expanded")).toBe("false");
});

test("a scroll moves it with its term; it closes only once the term leaves the screen", () => {
  render(<Term id="heap">heap</Term>);
  const b = screen.getByRole("button", { name: "heap" });
  let top = 100;
  b.getBoundingClientRect = () => ({ left: 10, top, bottom: top + 20, right: 60, width: 50, height: 20, x: 10, y: top, toJSON: () => ({}) });
  fireEvent.click(b);
  const pop = () => document.getElementById(b.getAttribute("aria-controls")!)!;
  expect(pop().style.top).toBe("124px");
  // A scroll elsewhere, or one that only moves the term, keeps the definition open beside it.
  top = 300;
  fireEvent.scroll(window);
  expect(b.getAttribute("aria-expanded")).toBe("true");
  expect(pop().style.top).toBe("324px");
  top = -50;
  fireEvent.scroll(window);
  expect(b.getAttribute("aria-expanded")).toBe("false");
});
