package com.example.leaks.download;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** GOLDEN: full buffering of a large object (the fetch-everything case). */
public class ReportDownloader {
    public byte[] fetchAll(InputStream in, int contentLength) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream(contentLength);
        byte[] buf = new byte[64 * 1024];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }
}
