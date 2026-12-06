package com.example.leaks.sql;

/** Mimics a driver's buffered row (one buffered row). */
public class BufferedRow {
    private final byte[][] cells;

    public BufferedRow(byte[][] data) {
        this.cells = data;
    }
}
