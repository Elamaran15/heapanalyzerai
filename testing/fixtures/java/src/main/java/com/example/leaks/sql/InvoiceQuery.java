package com.example.leaks.sql;

import com.example.leaks.sql.BufferedRow;
import com.example.leaks.sql.BufferedResultSet;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** GOLDEN: buffered JDBC result set + one Map per row. */
public class InvoiceQuery {
    public BufferedResultSet lastResult;

    public List<Map<String, Object>> loadAllRows(int rows, int colBytes) {
        BufferedResultSet rs = new BufferedResultSet();
        List<Map<String, Object>> all = new ArrayList<>();
        for (int i = 0; i < rows; i++) {
            byte[][] cols = {new byte[colBytes], new byte[colBytes], new byte[colBytes]};
            rs.add(new BufferedRow(cols));
            Map<String, Object> m = new HashMap<>();
            m.put("ID", i);
            all.add(m);
        }
        lastResult = rs;
        return all;
    }
}
