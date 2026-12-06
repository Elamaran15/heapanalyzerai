package com.example.leaks.nest;

/** Nested, local and anonymous classes; the compiled .class names are the ground truth. */
public class Nesting {
    static final Runnable FIRST = new Runnable() {
        public void run() {}
    };

    private int count;

    static class StaticInner {
        Runnable r = new Runnable() {
            public void run() {}
        };
    }

    class Inner {
        int depth;
    }

    void work() {
        class Local {
            int n;
        }
        Object o = new Object() {};
    }

    enum Mode {
        PLAIN,
        CUSTOM {
            int extra;
        };

        int weight;
    }

    Runnable outerAnon = new Runnable() {
        public void run() {
            Object inner = new Object() {};
        }
    };

    Runnable fromLambda = () -> {
        Object o = new Object() {};
    };

    void other() {
        class Local {
            int m;
        }
    }
}
