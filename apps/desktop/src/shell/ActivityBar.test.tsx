import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ActivityBar } from "./ActivityBar";

describe("ActivityBar", () => {
  it("shows a side panel toggle that reports its state", () => {
    const onToggleSide = vi.fn();
    render(<ActivityBar current="story" onPick={() => {}} sideOpen={false} onToggleSide={onToggleSide} />);
    const btn = screen.getByRole("button", { name: "Show side panel" });
    expect(btn.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(btn);
    expect(onToggleSide).toHaveBeenCalledTimes(1);
  });

  it("names the toggle Hide when the panel is open", () => {
    render(<ActivityBar current="story" onPick={() => {}} sideOpen onToggleSide={() => {}} />);
    expect(screen.getByRole("button", { name: "Hide side panel" }).getAttribute("aria-pressed")).toBe("true");
  });
});
