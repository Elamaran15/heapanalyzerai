import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.locks.LockSupport;

/** Virtual threads in a heap dump: two mounted (spinning) and three parked, plus a Thread subclass. */
public final class VThreadsDemo {
    static volatile long sink;

    static final class NamedWorker extends Thread {
        private final String name = "subclass-field-not-the-thread-name";
        NamedWorker() { super("platform-subclass-1"); setDaemon(true); }
        @Override public void run() { LockSupport.park(); sink += name.length(); }
    }

    static void spin(byte[] local) {
        while (true) { sink += local.length; }
    }

    public static void main(String[] args) throws Exception {
        List<Thread> keep = new ArrayList<>();
        for (int i = 1; i <= 2; i++) {
            keep.add(Thread.ofVirtual().name("vt-busy-" + i).start(() -> spin(new byte[4096])));
        }
        for (int i = 1; i <= 3; i++) {
            keep.add(Thread.ofVirtual().name("vt-parked-" + i).start(LockSupport::park));
        }
        Thread w = new NamedWorker();
        w.start();
        keep.add(w);
        Thread.sleep(1000);
        Files.writeString(Path.of(args[0]), Long.toString(ProcessHandle.current().pid()));
        Thread.sleep(600_000);
        System.out.println(keep.size());
    }
}
