import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { FrameView, Origin, ThreadStack } from "../../ipc/types";
import { CallStackPane } from "./CallStackPane";

const f = (class_name: string, method: string, origin: Origin): FrameView => ({ class_name, method, source_file: null, line: null, native: false, locals: [], origin, locals_detail: [], retained_bytes: null });
const stack: ThreadStack = {
  frames: [f("com.example.App", "run", "app"), f("org.h2.command.Query", "query", "lib"), f("org.h2.expression.Function", "getValue", "lib")],
  folds: [{ start: 1, end: 2, label: "Library code" }],
};
afterEach(cleanup);

describe("CallStackPane", () => {
  it("a selected frame inside a collapsed group is shown and is the tab stop", () => {
    render(<CallStackPane thread={{ serial: 1, name: "main" }} stack={stack} current={2} />);
    const row = screen.getByText(".getValue").closest("button")!;
    expect(row.getAttribute("aria-current")).toBe("true");
    expect(row.tabIndex).toBe(0);
  });

  it("a frame outside every group leaves the groups closed", () => {
    render(<CallStackPane thread={{ serial: 1, name: "main" }} stack={stack} current={0} />);
    expect(screen.queryByText(".getValue")).toBeNull();
  });

  it("a frame reads as Class.method:line on one line, with its package below", () => {
    const one: ThreadStack = {
      frames: [
        { ...f("com.example.logistics.platform.dispatch.routing.sync.ClusterBarrier", "await", "app"), source_file: "ClusterBarrier.java", line: 212 },
        f("com.example.jobs.util.BatchWindowScope$$Lambda$2048+0x0000000801a3c4d8", "accept", "app"),
      ],
      folds: [],
    };
    render(<CallStackPane thread={{ serial: 1, name: "main" }} stack={one} current={0} />);
    const row = screen.getByRole("button", { name: /^ClusterBarrier ?\.await ?:212/ });
    expect(row.querySelector(".cs-class")!.textContent).toBe("ClusterBarrier");
    expect(row.querySelector(".cs-pkg")!.textContent).toBe("com.example.logistics.platform.dispatch.routing.sync");
    // A generated lambda class keeps its owner's name, not its 0x… suffix.
    expect(screen.getByRole("button", { name: /^BatchWindowScope\$\$Lambda ?\.accept/ })).toBeTruthy();
  });
});
