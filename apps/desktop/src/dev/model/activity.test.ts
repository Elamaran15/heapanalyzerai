import { describe, expect, it } from "vitest";
import { threads } from "../mockIpc";
import type { Frame, ThreadInfo } from "../../ipc/types";
import { classify, poolKey, stackHash, summarize } from "./activity";

const app = ["com.example.shop"];
const named = (n: string) => threads.find((t) => t.name === n)!;
const run = (t: ThreadInfo, mode: "plain" | "expert" = "expert") => {
  const a = classify(t, app);
  return { a, s: summarize(t, a, mode) };
};

describe("classify + summarize", () => {
  it("crash stack without a known large local", () => {
    const { a, s } = run(named("download-worker-3"));
    expect(a.kind).toBe("crashed");
    expect(a.frame_index).not.toBeNull();
    expect(s).toBe("Ran out of memory in ArchiveDownloader.readFully");
  });
  it("Was growing only when a large local is supplied", () => {
    const t = named("download-worker-3");
    expect(summarize(t, classify(t, app), "expert", { largeLocal: "512 MB buffer" })).toBe(
      "Was growing a 512 MB buffer in ArchiveDownloader.readFully when memory ran out",
    );
  });
  it("postgres socket wait", () => {
    const { a, s } = run(named("http-nio-8080-exec-4"));
    expect(a.kind).toBe("waiting_db");
    expect(s).toBe("Waiting for a database response (PostgreSQL) in OrderRepository.findByCustomer");
  });
  it("parked pool worker", () => {
    const { a, s } = run(named("download-worker-1"));
    expect(a.kind).toBe("idle_pool");
    expect(s).toBe("Idle, waiting for work in the download-worker pool");
  });
  it("sleep", () => {
    const { a, s } = run(named("scheduling-1"));
    expect(a.kind).toBe("sleeping");
    expect(s).toBe("Sleeping in CacheWarmer.loop");
  });
  it("jvm threads", () => {
    for (const n of ["Reference Handler", "Finalizer", "Signal Dispatcher"]) expect(run(named(n)).a.kind).toBe("jvm");
    expect(run(named("Finalizer")).s).toBe("JVM housekeeping threads, no application code");
  });
  it("unknown", () => {
    const f: Frame = { class_name: "x.Y", method: "z", source_file: null, line: null, native: false, locals: [] };
    const { a, s } = run({ serial: 1, name: "t", object_id: 1, frames: [f] });
    expect(a.kind).toBe("unknown");
    expect(s).toBe("Running Y.z");
  });
});

const fr = (class_name: string, method: string): Frame => ({ class_name, method, source_file: null, line: null, native: false, locals: [] });
const th = (frames: Frame[]): ThreadInfo => ({ serial: 1, name: "t", object_id: 1, frames });
const appF = fr("com.example.shop.Svc", "go");

describe("rule boundaries", () => {
  it("file channel read is not a network wait", () => {
    expect(run(th([fr("sun.nio.ch.FileChannelImpl", "read"), appF])).a.kind).not.toBe("waiting_network");
  });
  it("java.net.URI in app code is not a network wait", () => {
    expect(run(th([fr("java.net.URI", "create"), appF])).a.kind).not.toBe("waiting_network");
  });
  it("socket read with no driver", () => {
    const r = run(th([fr("sun.nio.ch.SocketDispatcher", "read0"), appF]));
    expect(r.a.kind).toBe("waiting_network");
    expect(r.s).toBe("Waiting for a network response in Svc.go");
  });
  it("driver above the socket read is not a db wait", () => {
    expect(run(th([fr("sun.nio.ch.SocketDispatcher", "read0"), fr("org.postgresql.X", "y"), appF])).a.kind).toBe("waiting_db");
    expect(run(th([fr("org.postgresql.X", "y"), fr("sun.nio.ch.SocketDispatcher", "read0")])).a.kind).not.toBe("waiting_db");
  });
  it("JDK 8 socketRead0 under a driver", () => {
    expect(run(th([fr("java.net.SocketInputStream", "socketRead0"), fr("java.net.SocketInputStream", "read"), fr("org.postgresql.X", "y"), appF])).a.kind).toBe("waiting_db");
  });
  it("JDK 17-21 Net.poll over NioSocketImpl.park under a driver", () => {
    const st = [fr("sun.nio.ch.Net", "poll"), fr("sun.nio.ch.NioSocketImpl", "park"), fr("sun.nio.ch.NioSocketImpl", "timedRead"),
      fr("java.net.Socket$SocketInputStream", "read"), fr("org.postgresql.X", "y"), appF];
    expect(run(th(st)).a.kind).toBe("waiting_db");
  });
  it("real accept and selector stacks are not db waits", () => {
    const stacks = [
      [["sun.nio.ch.Net", "accept"], ["sun.nio.ch.NioSocketImpl", "accept"], ["java.net.ServerSocket", "implAccept"], ["java.net.ServerSocket", "platformImplAccept"]],
      [["sun.nio.ch.Net", "accept"], ["sun.nio.ch.ServerSocketChannelImpl", "implAccept"], ["sun.nio.ch.ServerSocketChannelImpl", "accept"], ["org.apache.tomcat.util.net.NioEndpoint", "serverSocketAccept"]],
      [["sun.nio.ch.WEPoll", "wait"], ["sun.nio.ch.WEPollSelectorImpl", "doSelect"], ["sun.nio.ch.SelectorImpl", "lockAndDoSelect"], ["sun.nio.ch.SelectorImpl", "select"]],
    ];
    for (const s of stacks) expect(run(th(s.map(([c, m]) => fr(c, m)))).a.kind).not.toBe("waiting_db");
  });
  it("running needs an app frame on top", () => {
    expect(run(th([appF])).s).toBe("Running Svc.go");
    expect(run(th([fr("x.Y", "z"), appF])).s).toBe("Running Y.z");
  });
  it("zero frames", () => {
    const r = run(th([]));
    expect(r.a).toMatchObject({ kind: "unknown", frame_index: null });
    expect(r.s).toMatch(/^Running /);
  });
});

describe("poolKey / stackHash", () => {
  it("strips trailing ids", () => {
    expect(poolKey("http-nio-8080-exec-7")).toBe("http-nio-8080-exec");
    expect(poolKey("scheduling-1")).toBe("scheduling");
    expect(poolKey("main")).toBe("main");
  });
  it("equal frames hash equal, different differ", () => {
    const [a, b] = [named("http-nio-8080-exec-4"), named("http-nio-8080-exec-7")];
    expect(stackHash(a)).toBe(stackHash(b));
    expect(stackHash(a)).not.toBe(stackHash(named("scheduling-1")));
  });
});
