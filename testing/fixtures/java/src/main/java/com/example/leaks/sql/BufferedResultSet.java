package com.example.leaks.sql;

import java.util.ArrayList;
import java.util.List;

/** Mimics a driver's fully-buffered result holder. */
public class BufferedResultSet {
    private final List<BufferedRow> rows = new ArrayList<>();

    public void add(BufferedRow r) {
        rows.add(r);
    }

    public List<BufferedRow> getRows() {
        return rows;
    }
}
