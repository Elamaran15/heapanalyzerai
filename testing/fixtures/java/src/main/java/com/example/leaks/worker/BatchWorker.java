package com.example.leaks.worker;

/** A Thread SUBCLASS holding in-flight data in frame locals (thread-name + locals test). */
public class BatchWorker extends Thread {
    private final int inFlightBytes;

    public BatchWorker(String name, int inFlightBytes) {
        super(name);
        this.inFlightBytes = inFlightBytes;
        setDaemon(true);
    }

    @Override
    public void run() {
        byte[] inFlight = new byte[inFlightBytes];
        String ownerId = new String("owner-in-flight-42");
        processBatch(inFlight, ownerId);
    }

    private void processBatch(byte[] inFlight, String ownerId) {
        while (true) {
            try {
                Thread.sleep(60_000);
            } catch (InterruptedException e) {
                return;
            }
            if (inFlight.length < 0) {
                System.out.println(ownerId);
            }
        }
    }
}
