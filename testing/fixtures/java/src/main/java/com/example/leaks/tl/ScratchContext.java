package com.example.leaks.tl;

public class ScratchContext {
    private final String slotId;
    private final byte[] scratch;

    public ScratchContext(String slotId, int scratchBytes) {
        this.slotId = slotId;
        this.scratch = new byte[scratchBytes];
    }

    public String getSlotId() {
        return slotId;
    }
}
