// Our own wording (FR-NC-03). `plain` is for readers who do not write code; `expert` is precise.
export interface GlossaryEntry {
  term: string;
  plain: string;
  expert: string;
}

export const GLOSSARY = {
  heap: {
    term: "Heap",
    plain: "The memory a Java program uses to keep its data while it runs.",
    expert: "The JVM-managed memory area where objects and arrays are allocated; its upper bound is set by -Xmx.",
  },
  "heap-dump": {
    term: "Heap dump",
    plain: "A snapshot of everything the program had in memory at one moment, saved to a file.",
    expert: "An HPROF file with every object, class, GC root and thread stack at the moment it was written.",
  },
  oom: {
    term: "OutOfMemoryError",
    plain: "The error Java raises when the program asks for more memory and none is left.",
    expert: "java.lang.OutOfMemoryError: thrown when an allocation cannot be satisfied, even after a full garbage collection.",
  },
  "gc-root": {
    term: "GC root",
    plain: "A starting point that Java always keeps, such as a running task. Anything it can reach stays in memory.",
    expert: "A reference the garbage collector treats as live by definition: thread stacks, static fields, JNI references, system classes.",
  },
  "shallow-size": {
    term: "Shallow size",
    plain: "How much memory one object takes by itself, not counting anything it points to.",
    expert: "The bytes occupied by the object's header and fields (or array elements), excluding referenced objects.",
  },
  "retained-size": {
    term: "Retained size",
    plain: "How much memory would be freed if this one object went away, including everything only it keeps alive.",
    expert: "The shallow size of the object plus every object it dominates, i.e. what a GC would reclaim if it became unreachable.",
  },
  dominator: {
    term: "Dominator",
    plain: "An object that is the only way to reach some other objects. Remove it and those go too.",
    expert: "Object X dominates Y if every path from the GC roots to Y passes through X; the immediate dominators form the dominator tree.",
  },
  thread: {
    term: "Thread",
    plain: "One line of work inside the program. A program runs many of them at once.",
    expert: "A java.lang.Thread with its own call stack; the dump records each thread's stack and state.",
  },
  "thread-state": {
    term: "Thread state",
    plain: "What a thread was doing when the snapshot was taken: working, waiting, sleeping or stuck.",
    expert: "The java.lang.Thread.State (RUNNABLE, BLOCKED, WAITING, TIMED_WAITING, ...) plus our grouping by what the top frames are doing.",
  },
  frame: {
    term: "Stack frame",
    plain: "One step in the chain of calls a thread was making. Frame 0 is the step it was on.",
    expert: "One method activation on a thread's call stack, with its class, method, source line and the objects its locals referenced.",
  },
  "call-stack": {
    term: "Call stack",
    plain: "The list of steps a thread was in the middle of, from where it started to where it was.",
    expert: "The ordered stack frames of one thread, from the entry point to the currently executing method.",
  },
  "local-variable": {
    term: "Local variable",
    plain: "Something a step was holding on to while it worked. The dump keeps what it held, not its name.",
    expert: "A slot in a frame's local table; HPROF records the objects referenced from frames as GC roots, without variable names.",
  },
  "object-id": {
    term: "Object id",
    plain: "A number the dump uses to tell objects apart. You only need it to look an object up.",
    expert: "The object's address as written in the dump, used to cross-reference objects, fields and roots.",
  },
  "class-loader": {
    term: "Class loader",
    plain: "The part of Java that loads program code. A leak here can keep a whole copy of the code in memory.",
    expert: "A java.lang.ClassLoader instance; every class is tied to one, and a leaked loader retains all its classes and their statics.",
  },
} satisfies Record<string, GlossaryEntry>;

export type TermId = keyof typeof GLOSSARY;
